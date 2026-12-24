package core

import (
	"strings"
	"testing"
)

// dip92 RECON (dipmon-go-92): the engine's own rec1_* records (ps92_rec1.rs: dip92_rec1_tests' run) through the state arms' block. It has no
// ledger, no preload and no _paper record: the block must read them as absent, not break; the common paper's row gives its paper P&L.
var d92Recs = []string{
	`{"ev":"run_start","t":1798100000000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip92":{"rec1":"log"},"was":{"dip92":{"rec1":"off"}},"path":"/root/dip/ledger_control_r147.json","t":1798100000100000000}`,
	`{"ev":"rec1_arm","name":"RECON","mode":"log","mint":"MintREC1A","cw":1,"lo":1012,"r2":0.017,"r5":0.017,"vsol":31500000000,"vtok":1021000000000000,"age":12,"used":0,"limit":0.12,"size":490000000,"k":12,"w":null,"t":1798100010000000000}`,
	`{"ev":"rec1_window_end","name":"RECON","mode":"log","mint":"MintREC1A","cw":1,"w":null,"why":"off","lo":1012,"hi":1013,"r2":0.017,"r5":0.017,"r5_max":0.027,"used":0,"k":12,"size":490000000,"drop":0.12,"t":1798100011000000000}`,
	`{"ev":"rec1_skip","name":"RECON","mode":"log","mint":"MintREC1B","why":"overlap_armed","detail":"t2","slot":1024,"r2":0.017,"r5":0.017,"t":1798100012000000000}`,
	`{"ev":"rec1_status","name":"RECON","mode":"log","held":false,"budget":null,"core":{"tokens":2,"looks":9,"on":4,"used":2,"windows":1,"full":0,"cool":0,"curves":40,"slots":60,"no_curve":0,"bad_curve":1,"list_open_slots":3},"windows":1,"open":0,` +
		`"not_armed":{"overlap_armed":1},"ends":{"off":1},"live":{"arms":0,"open":0,"not_armed":{},"armed_after_waiting":0,"tries":0,"lands":0,"failed":0,"fee_failed":0,"fills":0,"exits":{},"closed":0,"unsold":0,"realized":0,"realized_n":0,"ends":{}},` +
		`"sender_off":0,"speed_us":{"tx_p50":0.1,"tx_p99":0.6,"slot_end_p50":1.5,"slot_end_p99":12.5},"keys":{"rec1":"log","rec1_min5":0.016,"rec1_min2":0.002,"rec1_max_slots":100,"rec1_cap":3,"rec1_limit":0.12,"rec1_size":0.49,"rec1_k":null,` +
		`"rec1_max_windows":4,"rec1_cooldown":2,"rec1_exit_slots":null,"rec1_exit_ms":null,"rec1_botdepth":"off","rec1_rivalgate":"off","rec1_max_fills":80,"rec1_fee_cap":0.6,"rec1_loss_cap":0.5,"rec1_max_vsol":null,"rec1_max_age":null},"t":1798100060000000000}`,
	`{"ev":"paper_status","arms":[{"kind":"rec1","name":"RECON","mode":"log","windows":1,"would_fills":0.5,"fills":0,"paper_fills":0.0,"paper_sol":0.0125,"sigma_sol":0.01,"live_sol":null,"paired":0,"blocked":null,"saved_sol":null,"capped":0,"trust":"borrowed","landing":"borrowed:*"}],` +
		`"model":"v2","pairs":0,"queue":0,"records":9,"sha":"e3b351de2cad","t":1798100065000000000,"trades":400,"windows":1}`,
}

func TestD92Recon(t *testing.T) {
	_, sec, R, _ := d90Text(t, d92Recs, "d92rec1")
	t.Log("\n" + strings.Join(sec.Lines, "\n"))
	for _, w := range []string{"RECON", "overlap_armed 1 (t2 1)", "off 1", "0.0125"} {
		if !strings.Contains(sec.Title+"\n"+strings.Join(sec.Lines, "\n"), w) {
			t.Errorf("the block misses %q", w)
		}
	}
	for _, w := range []string{"LEDGER", "preload", "dumps", "?"} {
		if strings.Contains(strings.Join(sec.Lines, "\n"), w) {
			t.Errorf("the block says %q: RECON has none", w)
		}
	}
	if !strings.Contains(sec.Title, "RECON (RC1") {
		t.Errorf("title %q", sec.Title)
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `RECON (key "rec1"): LOG`) {
		t.Errorf("CONTROL STATE without RECON's mode:\n%s", ctl)
	}
	if d52Sec(R, "d90bn1") != nil || d52Sec(R, "d91rec") != nil {
		t.Error("another part's block without a record of it")
	}
	// live records of the kind count under it, never under T2 / the re-arm
	live := append(append([]string{}, d92Recs...),
		`{"ev":"presend_live_arm","kind":"rec1","w":7,"mint":"MintREC1C","cw":2,"arm_slot":2000,"en_slot":2004,"k":12,"spend":490000000,"drop":0.12,"dry":false,"t":1798100070000000000}`,
		`{"ev":"presend_live_disarm","kind":"rec1","w":7,"mint":"MintREC1C","why":"lapsed","rec1":{"cw":2,"arm_slot":2000,"en_slot":2004,"sent":0,"why":"lapsed"},"t":1798100071000000000}`)
	_, sec, _, _ = d90Text(t, live, "d92rec1")
	if !strings.Contains(strings.Join(sec.Lines, "\n"), "\"kind\": \"rec1\" records (whole file, to the newest record): arms 1") {
		t.Errorf("the live window is not counted:\n%s", strings.Join(sec.Lines, "\n"))
	}
	if laneKind("rec1") != "RC1" || d63Arm("rec1") != "rec1" {
		t.Error("the kind's short type")
	}
}
