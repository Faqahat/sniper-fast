package core

import (
	"strings"
	"testing"
)

// dip68 MC1: synthetic records in the engine's own formats (ps68_mc1.rs): the keys (one nested object), the preload, LOG windows on two
// PKT days with their paper dumps, a status, then live: an armed window and one not armed, three tries (one per tier), their landings,
// a fill on tier 1, its exit / realized / window end, run_end.dip68_mc1.
const (
	mc1Keys    = `"mc1_thr":0.85,"mc1_size_base":0.5,"mc1_tiers":[[0.045,1.0],[0.08,1.5],[0.11,2.0]],"mc1_k":12,"mc1_max_windows":1,"mc1_exit":1,"mc1_cooldown":2,"mc1_overlap":"skip","mc1_send":"base","mc1_preload":"/root/dip/mc1_preload.json","mc1_max_fills":150,"mc1_fee_cap":0.3,"mc1_loss_cap":0.1`
	mc1KeysDef = `"mc1_thr":0.7,"mc1_size_base":0.5,"mc1_tiers":[[0.045,1.0],[0.08,1.5],[0.11,2.0]],"mc1_k":12,"mc1_max_windows":1,"mc1_exit":1,"mc1_cooldown":2,"mc1_overlap":"skip","mc1_send":"base","mc1_preload":"/root/dip/mc1_preload.json","mc1_max_fills":150,"mc1_fee_cap":0.3,"mc1_loss_cap":0.1`
)

var d68mc1Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"dip68":{"mc1":{"mc1":"log",` + mc1Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012346100000000,"was":{"dip68":{"mc1":{"mc1":"off",` + mc1KeysDef + `}}}}`,
	`{"built_unix":1795000000,"creators":41000,"cutoff_slot":383000000,"ev":"mc1_preload","ledger":5200,"ok":true,"path":"/root/dip/mc1_preload.json","payers":39000,"t":1795012347000000000}`,
	`{"cw":1,"ev":"mc1_arm","fire_slot":400,"hi":406,"lo":401,"mint":"MintM1","mode":"log","name":"MC1","not_armed":null,"overlap":null,"score":0.91,"t":1795012350000000000,"w":null,"x":{"age":3.0}}`,
	`{"cw":1,"ev":"mc1_paper","fills":0.6,"gate":3,"gross":0.012,"idx":40,"mint":"MintM1","name":"MC1","offsets":20,"seller":"Sel1","size":0.7,"slot":403,"sol":2.1,"t":1795012351000000000,"vdrop":0.06,"vpre":40.2}`,
	`{"cw":1,"ev":"mc1_paper","fills":0.4,"gate":0,"gross":-0.004,"idx":12,"mint":"MintM1","name":"MC1","offsets":20,"seller":"Sel2","size":0.5,"slot":405,"sol":1.0,"t":1795012352000000000,"vdrop":0.03,"vpre":38.0}`,
	`{"cw":1,"ev":"mc1_window_end","fires":2,"hi":406,"lo":401,"max_score":0.91,"mint":"MintM1","name":"MC1","t":1795012353000000000,"w":null}`,
	`{"cw":2,"ev":"mc1_arm","fire_slot":900,"hi":906,"lo":901,"mint":"MintM2","mode":"log","name":"MC1","not_armed":null,"overlap":"t2","score":0.88,"t":1795098750000000000,"w":null,"x":{}}`,
	`{"cw":2,"ev":"mc1_paper","fills":1.0,"gate":5,"gross":0.02,"idx":3,"mint":"MintM2","name":"MC1","offsets":20,"seller":"Sel3","size":0.5,"slot":902,"sol":3.0,"t":1795098751000000000,"vdrop":0.05,"vpre":45.0}`,
	`{"budget":null,"core":{"fires":9,"gate_rows":120,"mints":340,"open":0,"papers":3,"rows":5400,"windows":2},"creates":350,"ev":"mc1_status","held":false,"keys":{` + mc1Keys + `},` +
		`"live":{"arms":0,"closed":0,"exits":{},"fee_failed":0,"fills":0,"lands":0,"not_armed":{},"open":0,"realized":0,"realized_n":0,"superseded":0,"tries":0,"unsold":0,"failed":0},` +
		`"mode":"log","name":"MC1","paper":{"days":{"11-18":{"fills":1.0,"gross":0.008,"n":2},"11-19":{"fills":1.0,"gross":0.02,"n":1}},"fills":2.0,"gross":0.028,"n":3},` +
		`"preload":{"ok":true,"path":"/root/dip/mc1_preload.json","cutoff_slot":383000000,"built_unix":1795000000,"creators":41000,"payers":39000,"ledger":5200},"t":1795098760000000000,"trades":88000,"windows":2}`,
	// live
	`{"dip68":{"mc1":{"mc1":"live",` + mc1Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795098800000000000,"was":{"dip68":{"mc1":{"mc1":"log",` + mc1Keys + `}}}}`,
	`{"cw":3,"ev":"mc1_arm","fire_slot":1000,"hi":1006,"lo":1001,"mint":"MintM3","mode":"live","name":"MC1","not_armed":null,"overlap":null,"score":0.93,"t":1795098810000000000,"w":101,"x":{}}`,
	`{"cw":4,"ev":"mc1_arm","fire_slot":1000,"hi":1006,"lo":1001,"mint":"MintM4","mode":"live","name":"MC1","not_armed":"max_windows","overlap":null,"score":0.9,"t":1795098810100000000,"w":null,"x":{}}`,
	`{"cw":3,"ev":"mc1_paper","fills":0.5,"gate":2,"gross":0.03,"idx":9,"mint":"MintM3","name":"MC1","offsets":20,"seller":"Sel4","size":0.75,"slot":1002,"sol":2.5,"t":1795098811000000000,"vdrop":0.09,"vpre":41.0}`,
	`{"ev":"presend_attempt","kind":"mc1","mc1":{"drop":0.088,"first_slot":1001,"size":500000000,"tier":0},"mint":"MintM3","n":0,"path":"lane-a","sig":"M3a","slot":1001,"w":101,"t":1795098810200000000}`,
	`{"ev":"presend_attempt","kind":"mc1","mc1":{"drop":0.154,"first_slot":1001,"size":750000000,"tier":1},"mint":"MintM3","n":1,"path":"lane-a","sig":"M3b","slot":1001,"w":101,"t":1795098810300000000}`,
	`{"ev":"presend_attempt","kind":"mc1","mc1":{"drop":0.208,"first_slot":1001,"size":1000000000,"tier":2},"mint":"MintM3","n":2,"path":"lane-a","sig":"M3c","slot":1002,"w":101,"t":1795098810400000000}`,
	`{"ev":"mc1_try_land","fee":5000,"idx":30,"lim":0.95,"min_out":1,"n":0,"name":"MC1","path":"lane-a","res":"slippage","send_slot":1001,"sig":"M3a","slot":1001,"t":1795098811100000000,"tier":0,"w":101}`,
	`{"ev":"mc1_try_land","fee":5000,"idx":44,"lim":0.9,"min_out":1,"n":1,"name":"MC1","path":"lane-a","res":"ok","send_slot":1001,"sig":"M3b","slot":1002,"t":1795098811200000000,"tier":1,"w":101}`,
	`{"ev":"mc1_try_land","fee":5000,"idx":50,"lim":0.85,"min_out":1,"n":2,"name":"MC1","path":"lane-a","res":"ata_exists","send_slot":1002,"sig":"M3c","slot":1002,"t":1795098811300000000,"tier":2,"w":101}`,
	`{"ev":"mc1_fill","mc1":{"cw":3,"drop":0.154,"fee":5000,"hi":1006,"lo":1001,"name":"MC1","path":"lane-a","slot":1002,"slots_into_window":1,"spend":750000000,"tier":1},"mint":"MintM3","sig":"M3b","sol_in":750000000,"t":1795098811250000000,"tokens":1000,"w":101}`,
	`{"ev":"presend_live_fill","kind":"mc1","w":101,"mint":"MintM3","sol_in":750000000,"spend":750000000,"t":1795098811260000000}`,
	`{"ev":"mc1_exit","name":"MC1","slot":1003,"t":1795098811500000000,"w":101,"why":"timer"}`,
	`{"ev":"presend_live_realized","kind":"mc1","w":101,"mint":"MintM3","pnl":40000000,"t":1795098812000000000}`,
	`{"cw":3,"ev":"mc1_live_end","hi":1006,"land":{"armed":[1001,1002],"empty":0,"first":null,"first_judged":null,"judged_to":1002,"landed":30,"per_slot":15.0,"sent":3,"sent_slots":2,"slots":2,"unsent":0},` +
		`"lo":1001,"mint":"MintM3","name":"MC1","sent":3,"t":1795098811400000000,"w":101,"why":"fill"}`,
	`{"ev":"run_end","presend_live":{"dip68_mc1":{"name":"MC1","mode":"live","held":false,"budget":null,"windows":4,"paper":{"n":4,"fills":2.5,"gross":0.058},"live_arms":1,"not_armed":{"max_windows":1},` +
		`"tries":3,"lands":3,"failed":2,"fee_failed":10000,"fills":1,"exits":{"timer":1},"closed":1,"unsold":0,"realized":40000000,"realized_n":1,"superseded":0,"ctl_changes":2,"ctl_errors":0}}}`,
}

func d68mc1Text(t *testing.T, recs []string) (string, *D43Section, *D52Report, *View) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d68mc1")
	if sec == nil {
		t.Fatalf("no d68mc1 section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R, v
}

func TestD68MC1Records(t *testing.T) {
	txt, sec, R, v := d68mc1Text(t, d68mc1Recs)
	for _, w := range []string{
		"MC1 LIVE · preload OK: creators 41,000, payers 39,000, ledger 5,200, cutoff slot 383,000,000, built ",
		"thr 0.85 · tiers 0.500 SOL at 4.5% / 0.750 SOL at 8.0% / 1.000 SOL at 11.0% · scorer: tokens 340, rows 5,400, gate rows 120, fires 9",
		"windows 4 (4 / day over 24.0 h), ended 1, open 0 · on a token with another window of ours t2 1 · by mode live 2 log 2",
		"PAPER by PKT day: 11-18 windows 1 dumps 2, exp. fills 1.0, gross +0.0080 | 11-19 windows 3 dumps 2, exp. fills 1.5, gross +0.0500",
		"STAGE 0 (log): dumps in windows 4 (gate passed at an offset 3), expected fills 2.5 of >= 500 (0%), PAPER gross +0.0580 SOL = +0.0232 per expected fill",
		"pass: the shadow value per fill >= 50% of it (+0.0116) over >= 500",
		"LIVE: arms 1 (not armed max_windows 1) · ends fill 1 · tries 3 (t0 1 / t1 1 / t2 1), landed 15.0 per armed slot (empty 0 of 2) · landings ata_exists 1 ok 1 slippage 1 (ok t1 1)",
		"fills 1 (t1 1) vs the paper's expected fills of the live windows 0.5 · REALIZED +0.0400 (1, 1 W) vs PAPER of the same windows +0.0300 (exp. fills 0.5) · exits timer 1",
		"budgets: fills 1 / 150 · failed-try fees 0.0000 / 0.3 SOL · realized +0.0400 vs loss cap 0.1 SOL · k 12 per slot (send base), exit 1 slot(s), cooldown 2, <= 1 window(s), overlap skip",
		"engine's run_end dip68_mc1: ",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "live"`, `"windows": 4`, `"paper_fills": 2.5`, `"live_arms": 1`, `"realized": 40000000`, `"11-19": {`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	// the nested keys: the mode and the changed threshold in CONTROL; the unchanged keys not
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`MC1 (key "mc1"): LIVE`, "off -> log", "log -> live", `MC1_THR (key "mc1_thr"): 0.85`} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	if strings.Contains(ctl, "mc1_k") || strings.Contains(ctl, "mc1_tiers") {
		t.Errorf("CONTROL lists unchanged MC1 keys:\n%s", ctl)
	}
	// the generic kind row: MC1's fill and realized (nothing consumed)
	rows, _ := v.KindRows()
	found := false
	for _, r := range rows {
		if r.Kind == "mc1" {
			found = r.Fills == 1 && r.Real == 40000000
		}
	}
	if !found {
		t.Errorf("no MC1 kind row with its fill: %+v", rows)
	}
}

// LOG only (no live record): no LIVE lines; a failed preload and a budget hit warn
func TestD68MC1LogPreloadBudget(t *testing.T) {
	txt, _, _, _ := d68mc1Text(t, d68mc1Recs[:10])
	if !strings.Contains(txt, "MC1 LOG · preload OK") || strings.Contains(txt, "LIVE:") || strings.Contains(txt, "budgets:") {
		t.Errorf("log:\n%s", txt)
	}
	recs := append(append([]string{}, d68mc1Recs[:2]...), `{"err":"/root/dip/mc1_preload.json: No such file","ev":"mc1_preload","in_use":false,"ok":false,"t":1795012347000000000}`)
	txt, sec, _, _ := d68mc1Text(t, recs)
	if !strings.Contains(txt, "preload FAILED (/root/dip/mc1_preload.json: No such file)") || sec.Tones[0] != "warn" {
		t.Errorf("preload failed:\n%s", txt)
	}
	recs = append(append([]string{}, d68mc1Recs[:24]...),
		`{"ev":"mc1_budget","fills":1,"name":"MC1","t":1795098813000000000,"what":"realized -0.1000 SOL <= -0.1000","why":"mc1_loss_cap"}`,
		`{"budget":"mc1_loss_cap","dip68":{"mc1":{"mc1":"log"}},"ev":"presend_live_ledger_mode","ok":true,"t":1795098813000000001,"was":{"dip68":{"mc1":{"mc1":"live"}}}}`)
	txt, sec, R, _ := d68mc1Text(t, recs)
	if !strings.Contains(txt, "MC1 LOG BUDGET mc1_loss_cap (realized -0.1000 SOL <= -0.1000): back to LOG") || sec.Tones[0] != "warn" {
		t.Errorf("budget:\n%s", txt)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, `MC1 (key "mc1"): LOG`) || !strings.Contains(ctl, "live -> log") {
		t.Errorf("CONTROL after the budget:\n%s", ctl)
	}
}

// only the keys (nothing scored yet): the block with the preload's absence
func TestD68MC1KeyOnly(t *testing.T) {
	txt, sec, _, _ := d68mc1Text(t, d68mc1Recs[:2])
	if !strings.Contains(txt, "MC1 LOG · preload NOT loaded (nothing scored)") || sec.Tones[0] != "warn" || !strings.Contains(txt, "windows 0, ended 0") {
		t.Errorf("key only:\n%s", txt)
	}
}
