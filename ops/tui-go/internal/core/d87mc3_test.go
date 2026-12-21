package core

import (
	"strings"
	"testing"
)

// dip87 MC3 (dipmon-go-87): the MC1 test's records under MC3's names (ps87_mc3.rs): the keys (one nested object), the preload, LOG windows on two
// PKT days with their paper dumps, a status, then live: an armed window and one not armed, three tries (one per tier), their landings,
// a fill on tier 1, its exit / realized / window end, run_end.dip87_mc3.
const (
	mc3Keys    = `"mc3_thr":0.85,"mc3_size_base":0.5,"mc3_tiers":[[0.045,1.0],[0.08,1.5],[0.11,2.0]],"mc3_k":12,"mc3_max_windows":1,"mc3_exit":1,"mc3_cooldown":2,"mc3_overlap":"skip","mc3_send":"base","mc3_preload":"/root/dip/mc1_preload.json","mc3_max_fills":150,"mc3_fee_cap":0.3,"mc3_loss_cap":0.1`
	mc3KeysDef = `"mc3_thr":0.7,"mc3_size_base":0.5,"mc3_tiers":[[0.045,1.0],[0.08,1.5],[0.11,2.0]],"mc3_k":12,"mc3_max_windows":1,"mc3_exit":1,"mc3_cooldown":2,"mc3_overlap":"skip","mc3_send":"base","mc3_preload":"/root/dip/mc1_preload.json","mc3_max_fills":150,"mc3_fee_cap":0.3,"mc3_loss_cap":0.1`
)

var d87mc3Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"dip87":{"mc3":{"mc3":"log",` + mc3Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012346100000000,"was":{"dip87":{"mc3":{"mc3":"off",` + mc3KeysDef + `}}}}`,
	`{"built_unix":1795000000,"creators":41000,"cutoff_slot":383000000,"ev":"mc3_preload","ledger":5200,"ok":true,"path":"/root/dip/mc1_preload.json","payers":39000,"t":1795012347000000000}`,
	`{"cw":1,"ev":"mc3_arm","fire_slot":400,"hi":406,"lo":401,"mint":"MintM1","mode":"log","name":"MC3","not_armed":null,"overlap":null,"score":0.91,"t":1795012350000000000,"w":null,"x":{"age":3.0}}`,
	`{"cw":1,"ev":"mc3_paper","fills":0.6,"gate":3,"gross":0.012,"idx":40,"mint":"MintM1","name":"MC3","offsets":20,"seller":"Sel1","size":0.7,"slot":403,"sol":2.1,"t":1795012351000000000,"vdrop":0.06,"vpre":40.2}`,
	`{"cw":1,"ev":"mc3_paper","fills":0.4,"gate":0,"gross":-0.004,"idx":12,"mint":"MintM1","name":"MC3","offsets":20,"seller":"Sel2","size":0.5,"slot":405,"sol":1.0,"t":1795012352000000000,"vdrop":0.03,"vpre":38.0}`,
	`{"cw":1,"ev":"mc3_window_end","fires":2,"hi":406,"lo":401,"max_score":0.91,"mint":"MintM1","name":"MC3","t":1795012353000000000,"w":null}`,
	`{"cw":2,"ev":"mc3_arm","fire_slot":900,"hi":906,"lo":901,"mint":"MintM2","mode":"log","name":"MC3","not_armed":null,"overlap":"t2","score":0.88,"t":1795098750000000000,"w":null,"x":{}}`,
	`{"cw":2,"ev":"mc3_paper","fills":1.0,"gate":5,"gross":0.02,"idx":3,"mint":"MintM2","name":"MC3","offsets":20,"seller":"Sel3","size":0.5,"slot":902,"sol":3.0,"t":1795098751000000000,"vdrop":0.05,"vpre":45.0}`,
	`{"budget":null,"core":{"fires":9,"gate_rows":120,"mints":340,"open":0,"papers":3,"rows":5400,"windows":2},"creates":350,"ev":"mc3_status","held":false,"keys":{` + mc3Keys + `},` +
		`"live":{"arms":0,"closed":0,"exits":{},"fee_failed":0,"fills":0,"lands":0,"not_armed":{},"open":0,"realized":0,"realized_n":0,"superseded":0,"tries":0,"unsold":0,"failed":0},` +
		`"mode":"log","name":"MC3","paper":{"days":{"11-18":{"fills":1.0,"gross":0.008,"n":2},"11-19":{"fills":1.0,"gross":0.02,"n":1}},"fills":2.0,"gross":0.028,"n":3},` +
		`"preload":{"ok":true,"path":"/root/dip/mc1_preload.json","cutoff_slot":383000000,"built_unix":1795000000,"creators":41000,"payers":39000,"ledger":5200},"t":1795098760000000000,"trades":88000,"windows":2}`,
	// live
	`{"dip87":{"mc3":{"mc3":"live",` + mc3Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795098800000000000,"was":{"dip87":{"mc3":{"mc3":"log",` + mc3Keys + `}}}}`,
	`{"cw":3,"ev":"mc3_arm","fire_slot":1000,"hi":1006,"lo":1001,"mint":"MintM3","mode":"live","name":"MC3","not_armed":null,"overlap":null,"score":0.93,"t":1795098810000000000,"w":101,"x":{}}`,
	`{"cw":4,"ev":"mc3_arm","fire_slot":1000,"hi":1006,"lo":1001,"mint":"MintM4","mode":"live","name":"MC3","not_armed":"max_windows","overlap":null,"score":0.9,"t":1795098810100000000,"w":null,"x":{}}`,
	`{"cw":3,"ev":"mc3_paper","fills":0.5,"gate":2,"gross":0.03,"idx":9,"mint":"MintM3","name":"MC3","offsets":20,"seller":"Sel4","size":0.75,"slot":1002,"sol":2.5,"t":1795098811000000000,"vdrop":0.09,"vpre":41.0}`,
	`{"ev":"presend_attempt","kind":"mc3","mc3":{"drop":0.088,"first_slot":1001,"size":500000000,"tier":0},"mint":"MintM3","n":0,"path":"lane-a","sig":"X3a","slot":1001,"w":101,"t":1795098810200000000}`,
	`{"ev":"presend_attempt","kind":"mc3","mc3":{"drop":0.154,"first_slot":1001,"size":750000000,"tier":1},"mint":"MintM3","n":1,"path":"lane-a","sig":"X3b","slot":1001,"w":101,"t":1795098810300000000}`,
	`{"ev":"presend_attempt","kind":"mc3","mc3":{"drop":0.208,"first_slot":1001,"size":1000000000,"tier":2},"mint":"MintM3","n":2,"path":"lane-a","sig":"X3c","slot":1002,"w":101,"t":1795098810400000000}`,
	`{"ev":"mc3_try_land","fee":5000,"idx":30,"lim":0.95,"min_out":1,"n":0,"name":"MC3","path":"lane-a","res":"slippage","send_slot":1001,"sig":"X3a","slot":1001,"t":1795098811100000000,"tier":0,"w":101}`,
	`{"ev":"mc3_try_land","fee":5000,"idx":44,"lim":0.9,"min_out":1,"n":1,"name":"MC3","path":"lane-a","res":"ok","send_slot":1001,"sig":"X3b","slot":1002,"t":1795098811200000000,"tier":1,"w":101}`,
	`{"ev":"mc3_try_land","fee":5000,"idx":50,"lim":0.85,"min_out":1,"n":2,"name":"MC3","path":"lane-a","res":"ata_exists","send_slot":1002,"sig":"X3c","slot":1002,"t":1795098811300000000,"tier":2,"w":101}`,
	`{"ev":"mc3_fill","mc3":{"cw":3,"drop":0.154,"fee":5000,"hi":1006,"lo":1001,"name":"MC3","path":"lane-a","slot":1002,"slots_into_window":1,"spend":750000000,"tier":1},"mint":"MintM3","sig":"X3b","sol_in":750000000,"t":1795098811250000000,"tokens":1000,"w":101}`,
	`{"ev":"presend_live_fill","kind":"mc3","w":101,"mint":"MintM3","sol_in":750000000,"spend":750000000,"t":1795098811260000000}`,
	`{"ev":"mc3_exit","name":"MC3","slot":1003,"t":1795098811500000000,"w":101,"why":"timer"}`,
	`{"ev":"presend_live_realized","kind":"mc3","w":101,"mint":"MintM3","pnl":40000000,"t":1795098812000000000}`,
	`{"cw":3,"ev":"mc3_live_end","hi":1006,"land":{"armed":[1001,1002],"empty":0,"first":null,"first_judged":null,"judged_to":1002,"landed":30,"per_slot":15.0,"sent":3,"sent_slots":2,"slots":2,"unsent":0},` +
		`"lo":1001,"mint":"MintM3","name":"MC3","sent":3,"t":1795098811400000000,"w":101,"why":"fill"}`,
	`{"ev":"run_end","presend_live":{"dip87_mc3":{"name":"MC3","mode":"live","held":false,"budget":null,"windows":4,"paper":{"n":4,"fills":2.5,"gross":0.058},"live_arms":1,"not_armed":{"max_windows":1},` +
		`"tries":3,"lands":3,"failed":2,"fee_failed":10000,"fills":1,"exits":{"timer":1},"closed":1,"unsold":0,"realized":40000000,"realized_n":1,"superseded":0,"ctl_changes":2,"ctl_errors":0}}}`,
}

func d87mc3Text(t *testing.T, recs []string) (string, *D43Section, *D52Report, *View) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d87mc3")
	if sec == nil {
		t.Fatalf("no d87mc3 section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R, v
}

func TestD87MC3Records(t *testing.T) {
	txt, sec, R, v := d87mc3Text(t, d87mc3Recs)
	for _, w := range []string{
		"MC3 LIVE · preload OK: creators 41,000, payers 39,000, ledger 5,200, cutoff slot 383,000,000, built ",
		"thr 0.85 · tiers 0.500 SOL at 4.5% / 0.750 SOL at 8.0% / 1.000 SOL at 11.0% · scorer: tokens 340, rows 5,400, gate rows 120, fires 9",
		"windows 4 (4 / day over 24.0 h), ended 1, open 0 · on a token with another window of ours t2 1 · by mode live 2 log 2",
		"PAPER by PKT day: 11-18 windows 1 dumps 2, exp. fills 1.0, gross +0.0080 | 11-19 windows 3 dumps 2, exp. fills 1.5, gross +0.0500",
		"STAGE 0 (log): dumps in windows 4 (gate passed at an offset 3), expected fills 2.5 of >= 500 (0%), PAPER gross +0.0580 SOL = +0.0232 per expected fill",
		"pass: the shadow value per fill >= 50% of it (+0.0116) over >= 500",
		"LIVE: arms 1 (not armed max_windows 1) · ends fill 1 · tries 3 (t0 1 / t1 1 / t2 1), landed 15.0 per armed slot (empty 0 of 2) · landings ata_exists 1 ok 1 slippage 1 (ok t1 1)",
		"fills 1 (t1 1) vs the paper's expected fills of the live windows 0.5 · REALIZED +0.0400 (1, 1 W) vs PAPER of the same windows +0.0300 (exp. fills 0.5) · exits timer 1",
		"budgets: fills 1 / 150 · failed-try fees 0.0000 / 0.3 SOL · realized +0.0400 vs loss cap 0.1 SOL · k 12 per slot (send base), exit 1 slot(s), cooldown 2, <= 1 window(s), overlap skip",
		"engine's run_end dip87_mc3: ",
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
	for _, w := range []string{`MC3 (key "mc3"): LIVE`, "off -> log", "log -> live", `MC3_THR (key "mc3_thr"): 0.85`} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	if strings.Contains(ctl, "mc3_k") || strings.Contains(ctl, "mc3_tiers") {
		t.Errorf("CONTROL lists unchanged MC3 keys:\n%s", ctl)
	}
	// the generic kind row: MC3's fill and realized (nothing consumed)
	rows, _ := v.KindRows()
	found := false
	for _, r := range rows {
		if r.Kind == "mc3" {
			found = r.Fills == 1 && r.Real == 40000000
		}
	}
	if !found {
		t.Errorf("no MC3 kind row with its fill: %+v", rows)
	}
}

// LOG only (no live record): no LIVE lines; a failed preload and a budget hit warn
func TestD87MC3LogPreloadBudget(t *testing.T) {
	txt, _, _, _ := d87mc3Text(t, d87mc3Recs[:10])
	if !strings.Contains(txt, "MC3 LOG · preload OK") || strings.Contains(txt, "LIVE:") || strings.Contains(txt, "budgets:") {
		t.Errorf("log:\n%s", txt)
	}
	recs := append(append([]string{}, d87mc3Recs[:2]...), `{"err":"/root/dip/mc1_preload.json: No such file","ev":"mc3_preload","in_use":false,"ok":false,"t":1795012347000000000}`)
	txt, sec, _, _ := d87mc3Text(t, recs)
	if !strings.Contains(txt, "preload FAILED (/root/dip/mc1_preload.json: No such file)") || sec.Tones[0] != "warn" {
		t.Errorf("preload failed:\n%s", txt)
	}
	recs = append(append([]string{}, d87mc3Recs[:24]...),
		`{"ev":"mc3_budget","fills":1,"name":"MC3","t":1795098813000000000,"what":"realized -0.1000 SOL <= -0.1000","why":"mc3_loss_cap"}`,
		`{"budget":"mc3_loss_cap","dip87":{"mc3":{"mc3":"log"}},"ev":"presend_live_ledger_mode","ok":true,"t":1795098813000000001,"was":{"dip87":{"mc3":{"mc3":"live"}}}}`)
	txt, sec, R, _ := d87mc3Text(t, recs)
	if !strings.Contains(txt, "MC3 LOG BUDGET mc3_loss_cap (realized -0.1000 SOL <= -0.1000): back to LOG") || sec.Tones[0] != "warn" {
		t.Errorf("budget:\n%s", txt)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, `MC3 (key "mc3"): LOG`) || !strings.Contains(ctl, "live -> log") {
		t.Errorf("CONTROL after the budget:\n%s", ctl)
	}
}

// only the keys (nothing scored yet): the block with the preload's absence
func TestD87MC3KeyOnly(t *testing.T) {
	txt, sec, _, _ := d87mc3Text(t, d87mc3Recs[:2])
	if !strings.Contains(txt, "MC3 LOG · preload NOT loaded (nothing scored)") || sec.Tones[0] != "warn" || !strings.Contains(txt, "windows 0, ended 0") {
		t.Errorf("key only:\n%s", txt)
	}
}

// MC3's realized counts in the RUN P&L as every arm's: the run total with MC3's realized minus the run total without it = its pnl
func TestD87MC3InRunNet(t *testing.T) {
	M := d52Model(t, d87mc3Recs)
	v, _ := d52View(M)
	var without []string
	for _, r := range d87mc3Recs {
		if !strings.Contains(r, `"presend_live_realized"`) {
			without = append(without, r)
		}
	}
	M2 := d52Model(t, without)
	v2, _ := d52View(M2)
	if v.Total-v2.Total != 40000000 {
		t.Errorf("RUN P&L with MC3's realized %d, without %d: the difference must be its +0.04 SOL", v.Total, v2.Total)
	}
}

// MC1 and MC3 in one journal: two blocks, each with its own records only
func TestD87MC3BesideMC1(t *testing.T) {
	recs := append(append([]string{}, d68mc1Recs[:len(d68mc1Recs)-1]...), d87mc3Recs[1:]...)
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	a, b := d52Sec(R, "d68mc1"), d52Sec(R, "d87mc3")
	if a == nil || b == nil {
		t.Fatalf("both blocks")
	}
	ja, jb := JSONDumps(a.JSON), JSONDumps(b.JSON)
	if !strings.Contains(ja, `"live_arms": 1`) || !strings.Contains(jb, `"live_arms": 1`) || !strings.Contains(ja, `"fills": 1`) || !strings.Contains(jb, `"fills": 1`) {
		t.Errorf("each block its own counts:\n%s\n%s", ja, jb)
	}
	rows, _ := v.KindRows()
	n := 0
	for _, r := range rows {
		if (r.Kind == "mc1" || r.Kind == "mc3") && r.Fills == 1 && r.Real == 40000000 {
			n++
		}
	}
	if n != 2 {
		t.Errorf("an MC1 and an MC3 kind row: %+v", rows)
	}
}

// no mc3 record: no MC3 block
func TestD87MC3Absent(t *testing.T) {
	M := d52Model(t, d68mc1Recs)
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d87mc3") != nil {
		t.Errorf("an MC3 block without an mc3 record")
	}
}
