package core

import (
	"strings"
	"testing"
)

// dip105 / dip106: GBX's block from the engine's own status record; a journal without it has no block
func TestD105GbxBlock(t *testing.T) {
	st := `{"ev":"gbx_status","t":1797957900000000000,"mode":"log","asked":"live","released":false,"lanes":[{"lane":"gbx-fra","region":"fra","key":"9xQeWvG8","per_sec":5,"token_left_s":null,"may_call":false,"calls":{}},{"lane":"gbx-ams","region":"ams","key":"9xQeWvG8","per_sec":5,"token_left_s":null,"may_call":false,"calls":{}}],` +
		`"list":{"age_s":31,"fresh":true,"validators":18,"slots":36124,"reads_ok":44,"reads_failed":1,"last_err":null},"coin_slots":212,"built":197,"sent":0,"fee_asked":433400000,"not_made":{"no_fee":3,"rate":12},` +
		`"keys":{"gbx_fee":2200000,"gbx_fee_cap":2500000,"gbx_tries":1,"gbx_max_age_s":180,"gbx_refresh_s":60,"gbx_cross":"on"},"ctl_changes":2,"ctl_errors":1}`
	rq := `{"ev":"gbx_request","t":1797957890000000000,"w":7,"n":1,"i":0,"mint":"M","slot":485565500,"leader":"L","region":"fra","lane":"gbx-fra","fee":2200000,"sent":false,"mode":"log"}`
	txt, sec, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, rq, rq, st}, "d105gbx")
	t.Log("\n" + txt)
	for _, w := range []string{"LOG", "2 lane(s): gbx-fra [fra, 5/s], gbx-ams [ams, 5/s]", "fee 2200000 lamports", "at most 2500000", "\"live\" was asked for and is NOT in force (held)", "connected list: 18 validators, 36124 slots, 31 s old (asked every 60 s, limit 180 s); reads 44 good, 1 failed",
		"coin-slots on a connected leader with a try 212", "GBX tries built 197", "sent 0", "fees asked 0.433400", "not made: no_fee 3, rate 12", "refused key values: 1", "gbx_request records 2"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block does not say %q", w)
		}
	}
	if sec.Tones[0] != "warn" {
		t.Errorf("a refused live is a warning")
	}
	// a list too old, a failed read, no lane: warnings
	old := strings.Replace(strings.Replace(st, `"age_s":31,"fresh":true`, `"age_s":400,"fresh":false`, 1), `"last_err":null`, `"last_err":"no_answer"`, 1)
	txt2, _, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, old}, "d105gbx")
	if !strings.Contains(txt2, "connected list TOO OLD (no GBX try): 18 validators, 36124 slots, 400 s old (limit 180 s)") || !strings.Contains(txt2, "the last read of the list failed: no_answer") {
		t.Errorf("the old list is not said:\n%s", txt2)
	}
	none := `{"ev":"gbx_status","t":1797957900000000000,"mode":"log","asked":"log","released":false,"lanes":[],"list":{"age_s":null,"fresh":false,"validators":0,"slots":0,"reads_ok":0,"reads_failed":0,"last_err":null},"coin_slots":0,"built":0,"sent":0,"fee_asked":0,"not_made":{},"keys":{"gbx_fee":0,"gbx_fee_cap":2500000,"gbx_tries":1,"gbx_max_age_s":180,"gbx_refresh_s":60,"gbx_cross":"on"},"ctl_changes":1,"ctl_errors":0}`
	txt3, _, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, none}, "d105gbx")
	if !strings.Contains(txt3, "NO LANE") || !strings.Contains(txt3, "connected list: none yet") || !strings.Contains(txt3, "no fee by key") || strings.Contains(txt3, "NOT in force") {
		t.Errorf("the empty part is not said:\n%s", txt3)
	}
	// dip107: live with the run's caps; a held live with the engine's reason; the alarm
	lv := strings.Replace(strings.Replace(st, `"mode":"log","asked":"live","released":false`, `"mode":"live","asked":"live","held":false,"why":null,"released":true,"answered":[41,2],"dropped":38,"out":{"copies":3,"windows":1,"fees":6599990,"book":7,"to_ask":2},"feed":{"exec_slot":485566544,"gaps":1,"chain_reads":[9,1]},"caps":{"fills":1,"fees":2200000,"sent":43,"failed":0,"probes":2,"start":2},"limits":{"gbx_max_fills":3,"gbx_run_fee_cap":10000000}`, 1), `"sent":0`, `"sent":43`, 1)
	txt4, sec4, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, lv}, "d105gbx")
	for _, w := range []string{"LIVE: copies are SENT", "this run (engine start 2): fills through GBX 1 of 3", "priority fees 0.002200 of 0.010000", "bundles accepted 41, not 2", "copies dropped 38", "probes 2", "sent 43", "out now and counted against the caps: 3 copies holding 0.006600", "1 window(s) that could still fill", "7 copies in the book", "the chain is asked for every copy before its fee is given back: 2 waiting", "reads 9 good, 1 failed", "gaps of the executed feed 1"} {
		if !strings.Contains(txt4, w) {
			t.Errorf("the live block does not say %q:\n%s", w, txt4)
		}
	}
	if sec4.Tones[0] == "warn" || strings.Contains(txt4, "NOT in force") {
		t.Errorf("a running live is no warning")
	}
	bad := strings.Replace(strings.Replace(lv, `"mode":"live","asked":"live","held":false,"why":null`, `"mode":"log","asked":"live","held":true,"why":"1 GBX-priced transaction(s) were seen FAILED on chain in this run: no live in this run"`, 1), `"failed":0`, `"failed":1`, 1)
	txt5, _, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, bad}, "d105gbx")
	if !strings.Contains(txt5, "NOT in force (1 GBX-priced transaction(s) were seen FAILED on chain in this run: no live in this run)") || !strings.Contains(txt5, "A GBX-PRICED TRANSACTION WAS SEEN FAILED ON CHAIN (1)") {
		t.Errorf("the alarm is not said:\n%s", txt5)
	}
	// no record of this part = no block (and SIZER's check records alone make no GBX block)
	M := d52Model(t, []string{`{"ev":"run_start","t":1797957800000000000}`, `{"ev":"sz1_guard","ok":true,"t":1797957800000000001}`})
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d105gbx") != nil {
		t.Errorf("a block without a record")
	}
}
