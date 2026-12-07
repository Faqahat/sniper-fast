package core

import (
	"fmt"
	"strings"
	"testing"
)

// dip69 SCH: synthetic records in the engine's own formats (ps69_sch.rs, SCH_RECORDS.md): the keys (one nested object), the ledger, LOG
// would-arms / skips / would-window ends on two PKT days, a status, then live: a T2 window beside an SCH window (arm, two tries, one
// failed, the fill, its exit / close / realized / rent back), a would-arm not armed, the live status, run_end.dip69_sch.
const (
	mSC1  = "MintSC1AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mSC2  = "MintSC2AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mSC3  = "MintSC3AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mSCL  = "MintSCLAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mSCT2 = "MintSCT2AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	// the engine's Keys::json() (sizes in SOL); "was" = the defaults
	schKeys    = `"sch_fee_cap":0.3,"sch_iqr_max":20.0,"sch_k":12,"sch_keep_bag":0.5,"sch_ledger":"/root/dip/sch_ledger.json","sch_loss_cap":0.15,"sch_max_fills":150,"sch_min_bots":3,"sch_min_buyers":2,"sch_min_pct":1.0,"sch_min_vsol":40.0,"sch_n_min":2,"sch_never_max":0.3,"sch_post":2,"sch_pre":2,"sch_q50_min":2.0,"sch_size":0.1,"sch_stop_after":60,"sch_stop_hours":2.0,"sch_stop_mean":-2.0,"sch_stop_tx":110`
	schKeysDef = `"sch_fee_cap":0.3,"sch_iqr_max":20.0,"sch_k":12,"sch_keep_bag":0.5,"sch_ledger":"/root/dip/sch_ledger.json","sch_loss_cap":0.15,"sch_max_fills":150,"sch_min_bots":3,"sch_min_buyers":3,"sch_min_pct":1.0,"sch_min_vsol":40.0,"sch_n_min":2,"sch_never_max":0.3,"sch_post":2,"sch_pre":2,"sch_q50_min":2.0,"sch_size":0.1,"sch_stop_after":60,"sch_stop_hours":2.0,"sch_stop_mean":-2.0,"sch_stop_tx":110`
	schGates   = `"gates":{"bag_kept":1.0,"bag_pct":3.4,"blocklist":null,"bots":4,"buyers":6,"vsol":52.1}`
	schLedRow  = `"ledger":[5,6.0,8.0,10.0,0.0]`
)

func schCross(slot int) string {
	return fmt.Sprintf(`"cross":{"bag_pct":3.4,"idx":2,"j":0,"sig":"Sig%d","slot":%d}`, slot, slot)
}

func schArm(sid, slot int, mint, mode, role, w, notArmed string, t int64) string {
	return fmt.Sprintf(`{"a":%d,"arm_slot":%d,"check_slot":%d,%s,"e":%d,"ev":"presend_sch_would_arm",%s,%s,"lim0":3.1e-8,"mint":"%s","mode":"%s","name":"SCH","not_armed":%s,"role":"%s","sid":%d,"t":%d,"t2_gates":{"age":40,"young_age":false},"w":%s,"wallet":"Wallet1"}`,
		slot+4, slot+4, slot+4, schCross(slot), slot+12, schGates, schLedRow, mint, mode, notArmed, role, sid, t, w)
}

func schEnd(sid, slot int, mint, mode, why string, d50In, wsIn bool, fill string, net, netT2 float64, w string, t int64) string {
	gross, grossT2 := "0.0", "0.0"
	if fill != "null" {
		gross, grossT2 = fmt.Sprint(net+0.0005), fmt.Sprint(netT2+0.0005)
	}
	return fmt.Sprintf(`{"a":%d,"arm_slot":%d,"cross_slot":%d,"crowdexit":null,"e":%d,"end":{"slot":%d,"why":"%s"},"ev":"presend_sch_window_end",%s,%s,"live_end":null,"live_fill":null,"mint":"%s","mode":"%s","name":"SCH","others":4,"overlap":null,`+
		`"paper":{"bill":0.0005,"exit_slot":%d,"gross":%s,"hold":2,"net":%v,"pmin":0.98,"size":0.1,"slots":2,"tries":24,"untradeable":false,"why":"tp"},`+
		`"paper_t2":{"bill":0.0005,"exit_slot":%d,"gross":%s,"hold":2,"net":%v,"pmin":0.98,"size":0.85,"slots":2,"tries":24,"untradeable":false,"why":"tp"},`+
		`"quiet_stop":false,"role":"normal","sid":%d,"t":%d,"t2_gates":{},"w":%s,"w_d50":null,"w_d50_in_window":%v,"w_first_sell":null,"w_sell":null,"w_sold_in_window":%v,"wallet":"Wallet1","would_fill":%s}`,
		slot+4, slot+4, slot, slot+12, slot+7, why, schGates, schLedRow, mint, mode, slot+8, gross, net, slot+8, grossT2, netT2, sid, t, w, d50In, wsIn, fill)
}

const schFill = `{"buy":true,"by_w":false,"drop_pct":13.1,"idx":10,"j":0,"lim":3.0e-8,"p":2.9e-8,"ref":3.4e-8,"sig":"FillSig","slot":1005,"sol":0.4,"tok":1000,"trader":"Dumper1","vsol":48.0}`

var d69Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	// the first read: "sch" log (one key changed from its default)
	`{"dip69":{"sch":{"sch":"log",` + schKeys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012346100000000,"was":{"dip69":{"sch":{"sch":"off",` + schKeysDef + `}}}}`,
	`{"built":"2026-11-17T20:00:00Z","days":6,"ev":"sch_ledger","first_day":"11-11","last_day":"11-16","ok":true,"pass_rule":812,"path":"/root/dip/sch_ledger.json","rows_sha256":"abc","rule":null,"t":1795012347000000000,"wallets":1234}`,
	// LOG on 11-18 PKT: two would-arms (normal, creator), a bag skip, a skip behind an armed re-arm window, two ends
	schArm(1, 1000, mSC1, "log", "normal", "null", "null", 1795012350000000000),
	`{"a":1104,"check_slot":1104,` + schCross(1100) + `,"e":1112,"ev":"presend_sch_skip",` + schGates + `,` + schLedRow + `,"mint":"MintSkip1","name":"SCH","role":"normal","t":1795012351000000000,"wallet":"Wallet2","why":"sch_bag"}`,
	`{"a":1204,"armed":{"kind":"rearm","w":7},"check_slot":1204,` + schCross(1200) + `,"e":1212,"ev":"presend_sch_skip",` + schGates + `,` + schLedRow + `,"mint":"MintSkip2","name":"SCH","role":"insider","t":1795012352000000000,"wallet":"Wallet3","why":"sch_blocked_armed"}`,
	schEnd(1, 1000, mSC1, "log", "w_sold", true, true, schFill, 0.0035, 0.0335, "null", 1795012360000000000),
	schArm(2, 2000, mSC2, "log", "creator", "null", "null", 1795012370000000000),
	schEnd(2, 2000, mSC2, "log", "quiet", false, false, "null", -0.000123, -0.000123, "null", 1795012380000000000),
	// 11-19 PKT: a would-arm whose window expired with a losing would-fill
	schArm(3, 3000, mSC3, "log", "insider", "null", "null", 1795098750000000000),
	schEnd(3, 3000, mSC3, "log", "expired", true, false, schFill, -0.002, -0.017, "null", 1795098760000000000),
	// the minute status (the engine's own stage-0 numbers: 352 would-arms / day over its session clock)
	`{"blocked":{"rearm":1},"budget":null,"budget_what":null,"cands":5,"crossings":4321,"days":{"11-18":{"ended":2,"fills":1,"net":0.003377,"net_t2":0.033377},"11-19":{"ended":1,"fills":1,"net":-0.002,"net_t2":-0.017}},` +
		`"ended":3,"ends":{"expired":1,"quiet":1,"w_sold":1},"ev":"sch_status","held":false,"keys":{` + schKeys + `},"ledger":{"ok":true,"wallets":1234,"pass_rule":812,"built":"2026-11-17T20:00:00Z","days":6,"first_day":"11-11","last_day":"11-16"},` +
		`"ledger_crossings":9,"live":{"arms":0,"closed":0,"exits":{},"failed":0,"fee_failed":0,"fee_today":0,"fills":0,"lands":0,"not_armed":{},"open":0,"realized":0,"realized_n":0,"superseded":0,"tries":0,"unsold":0},` +
		`"mode":"log","name":"SCH","open":1,"paper":{"n":2,"net":0.001377,"size":0.1},"paper_t2":{"n":2,"net":0.016377},"pending":2,"skips":{"sch_bag":1,"sch_blocked_armed":1,"sch_empty_window":1},` +
		`"stage0":{"arms_ok":true,"arms_per_day":352.0,"model_msol":24.8,"paper_msol_per_fill_t2":8.1885,"paper_ok":false,"w_in_ok":true,"w_in_window":0.6667,"would_fills":2},` +
		`"t":1795098770000000000,"w_d50_in":2,"w_sold_in":1,"would_arms":3,"would_fills":2,"would_role":{"creator":1,"insider":1,"normal":1}}`,
	// LIVE: log -> live (the owner wrote log first, so no hold)
	`{"dip69":{"sch":{"sch":"live",` + schKeys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795098800000000000,"was":{"dip69":{"sch":{"sch":"log",` + schKeys + `}}}}`,
	// a T2 window (untagged) with its fill / realized / rent: the run's other kind
	`{"ev":"presend_live_arm","w":100,"mint":"` + mSCT2 + `","trig":{"pct":7.0,"sol":2.0},"t":1795098805000000000}`,
	`{"ev":"presend_attempt","dry":false,"path":"lane-a","sig":"T2a","t":1795098805100000000,"w":100}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":0,"path":"lane-a","res":"ok","sig":"T2a","t":1795098805200000000,"t_send":1795098805100000000,"w":100}`,
	`{"ev":"presend_live_fill","w":100,"mint":"` + mSCT2 + `","path":"lane-a","sig":"T2a","sol_in":850000000,"t":1795098805200000000}`,
	`{"ev":"presend_live_disarm","w":100,"mint":"` + mSCT2 + `","why":"filled","t":1795098805300000000}`,
	`{"ev":"presend_live_close","w":100,"mint":"` + mSCT2 + `","result":"sold","exit_why":"time-limit"}`,
	`{"ev":"presend_live_realized","w":100,"mint":"` + mSCT2 + `","pnl":20000000,"src":"tx"}`,
	`{"ev":"presend_live_ata_close","mint":"` + mSCT2 + `","ok":true,"delta":2039280}`,
	// the SCH window w101: its would-arm, the arm, two tries (one failed at 5,000), the fill (12 tx behind), exit / close / realized / rent
	schArm(4, 4000, mSCL, "live", "normal", "101", "null", 1795098810000000000),
	`{"dry":false,"drop":0.12,"en_slot":4012,"ev":"presend_live_arm","k":12,"kind":"sch","lim0":3.1e-8,"mint":"` + mSCL + `","sch":{"a":4004,"cross_slot":4000,"e":4012,` + schLedRow + `,"role":"normal","sid":4,"wallet":"Wallet1"},"spend":100000000,"t":1795098810000000001,"w":101}`,
	`{"dry":false,"ev":"presend_attempt","kind":"sch","mint":"` + mSCL + `","n":0,"path":"lane-a","sig":"S1","slot":4004,"t":1795098810100000000,"w":101}`,
	`{"dry":false,"ev":"presend_attempt","kind":"sch","mint":"` + mSCL + `","n":1,"path":"lane-b","sig":"S2","slot":4005,"t":1795098810200000000,"w":101}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"kind":"sch","path":"lane-a","res":"6042","sig":"S1","t":1795098810300000000,"t_send":1795098810100000000,"w":101}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":0,"kind":"sch","path":"lane-b","res":"ok","sig":"S2","t":1795098810400000000,"t_send":1795098810200000000,"w":101}`,
	`{"ev":"presend_live_fill","kind":"sch","mint":"` + mSCL + `","path":"lane-b","sch":{"a":4004,"cross_slot":4000,"e":4012,"fee":5090,"lim":3.0e-8,"name":"SCH","path":"lane-b","sid":4,"slots_into_window":1,"spend":100000000,"tip":200000,` +
		`"trig":{"idx":10,"slot":4005,"src":"tape"},"tx_behind":12,"w_sold_before":false,"wallet":"Wallet1"},"sig":"S2","sol_in":100000000,"spend":100000000,"t":1795098810400000001,"tx_behind":12,"w":101}`,
	`{"ev":"presend_live_disarm","kind":"sch","mint":"` + mSCL + `","sch":{"a":4004,"cross_slot":4000,"e":4012,"others":3,"sid":4,"wallet":"Wallet1"},"t":1795098810500000000,"w":101,"why":"filled"}`,
	`{"ev":"presend_live_exit","kind":"sch","mint":"` + mSCL + `","slots_held":2,"t":1795098811000000000,"w":101,"why":"tp"}`,
	`{"ev":"presend_live_close","exit_why":"tp","kind":"sch","mint":"` + mSCL + `","result":"sold","t":1795098811100000000,"w":101}`,
	`{"ev":"presend_live_realized","kind":"sch","mint":"` + mSCL + `","pnl":4000000,"sch":{"sid":4,"spend":100000000},"src":"tx","t":1795098811200000000,"w":101}`,
	`{"ev":"presend_live_ata_close","mint":"` + mSCL + `","ok":true,"delta":2039280}`,
	// a would-arm the breaker kept from going live (the would-window still runs)
	schArm(5, 5000, "MintSC5", "live", "normal", "null", `"breaker"`, 1795098820000000000),
	`{"blocked":{"rearm":1},"budget":null,"budget_what":null,"cands":6,"crossings":4400,"days":{},"ended":3,"ends":{},"ev":"sch_status","held":false,"keys":{` + schKeys + `},"ledger":null,` +
		`"ledger_crossings":11,"live":{"arms":1,"closed":1,"exits":{"tp":1},"failed":1,"fee_failed":5000,"fee_today":5000,"fills":1,"lands":2,"not_armed":{"breaker":1},"open":0,"realized":4000000,"realized_n":1,"superseded":0,"tries":2,"unsold":0},` +
		`"mode":"live","name":"SCH","open":2,"paper":{"n":2,"net":0.001377,"size":0.1},"paper_t2":{"n":2,"net":0.016377},"pending":1,"skips":{"sch_bag":1,"sch_blocked_armed":1},` +
		`"stage0":{"arms_ok":true,"arms_per_day":352.0,"model_msol":24.8,"paper_msol_per_fill_t2":8.1885,"paper_ok":false,"w_in_ok":true,"w_in_window":0.6667,"would_fills":2},` +
		`"t":1795098830000000000,"w_d50_in":2,"w_sold_in":1,"would_arms":5,"would_fills":2,"would_role":{}}`,
	`{"ev":"run_end","presend_live":{"dip69_sch":{"name":"SCH","mode":"live","held":false,"budget":null,"would_arms":5,"ended":3,"would_fills":2,"paper_net":[0.001377,0.016377],"paper_n":[2,2],` +
		`"live_arms":1,"tries":2,"lands":2,"failed":1,"fee_failed":5000,"fills":1,"exits":{"tp":1},"closed":1,"realized":4000000,"realized_n":1,"superseded":0,"ctl_changes":2,"ctl_errors":0}}}`,
}

func d69Text(t *testing.T, recs []string) (string, *D43Section, *D52Report, *View) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d69sch")
	if sec == nil {
		t.Fatalf("no d69sch section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R, v
}

func wantAll(t *testing.T, txt string, ws []string) {
	t.Helper()
	for _, w := range ws {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
}

// LOG only: the mode, the ledger, the would-arms / skips / ends / paper by PKT day and the STAGE-0 line from the engine's status
func TestD69SCHLog(t *testing.T) {
	txt, sec, R, v := d69Text(t, d69Recs[:12])
	wantAll(t, txt, []string{
		"SCH LOG · ledger 1,234 wallets (812 pass the rule), built 2026-11-17T20:00:00Z, 6 days 11-11..11-16 · crossings 4,321 (ledger wallets 9, candidates 5, pending 2) · size 0.1 SOL, k 12",
		"  would-arms 3 (3 / day over 24.0 h), by role creator 1 insider 1 normal 1 · skips bag 1 blocked_armed 1 (armed window: RA 1) · open 1",
		"  ended 3 (expired 1 quiet 1 w_sold 1) · W's >= 50% sell in [a, e] 2 (67%) · W sold after the arm in the window 1 (33%) · would-fills 2 (67% of the ended)",
		"  PAPER (log, never in the run total): net +0.0014 SOL at 0.100 SOL (2 would-fills) · +0.0164 SOL at the T2 size 0.850 (2) = +8.2 mSOL per would-fill (the model 24.8: pass >= 12.4)",
		"  by PKT day (arm day): 11-18 arms 2 ended 2 would-fills 1 paper +0.0034 / T2 +0.0334 | 11-19 arms 1 ended 1 would-fills 1 paper -0.0020 / T2 -0.0170",
		"  STAGE-0 (log, 2-3 days): would-arms/day 352 [ok] (pass 300-400) · W's >= 50% sell in the window 67% [ok] (pass >= 55%; the study's paper 70%) · paper +8.2 mSOL per would-fill at the T2 size [wait] (pass >= 12.4 and positive over >= 150: n 2) · the engine's status ",
	})
	if strings.Contains(txt, "LIVE:") || strings.Contains(txt, "budgets") || len(sec.Tones) != 0 {
		t.Errorf("log only: no LIVE lines, no tones:\n%s %v", txt, sec.Tones)
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "log"`, `"would_arms": 3`, `"w_d50_in": 2`, `"paper_n_t2": 2`, `"sch_bag": 1`, `"11-19": {`, `"src": "the engine's status`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	// CONTROL STATE: the mode and the changed key; the unchanged keys not
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`SCH (key "sch"): LOG`, "off -> log", `SCH_MIN_BUYERS (key "sch_min_buyers"): 2`} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	if strings.Contains(ctl, "sch_k") || strings.Contains(ctl, "sch_size") {
		t.Errorf("CONTROL lists unchanged SCH keys:\n%s", ctl)
	}
	// PAPER never moves the run P&L; the tab shows the sections
	if v.Total != 0 || !R.Any52 {
		t.Fatalf("log moved the run P&L (%d) or Any52 %v", v.Total, R.Any52)
	}
}

// without a status record: the STAGE-0 numbers are counted from the records (would-arms / day over the records' span)
func TestD69SCHStage0FromRecords(t *testing.T) {
	recs := append(append([]string{}, d69Recs[:11]...),
		schArm(6, 6000, "MintSC6", "log", "normal", "null", "null", 1795099000000000000))
	txt, _, _, _ := d69Text(t, recs)
	wantAll(t, txt, []string{
		"  would-arms 4 (4 / day over 24.1 h)",
		"  STAGE-0 (log, 2-3 days): would-arms/day 4 [no] (pass 300-400) · W's >= 50% sell in the window 67% [ok]",
		"paper +8.2 mSOL per would-fill at the T2 size [wait] (pass >= 12.4 and positive over >= 150: n 2) · counted from the records",
	})
	if strings.Contains(txt, "crossings") {
		t.Errorf("crossings need the status:\n%s", txt)
	}
}

// LIVE: the arms, tries, landings, fills, realized, NET, budgets vs the keys, the stage-1 stop lines, the recent trades, run_end
func TestD69SCHLive(t *testing.T) {
	txt, sec, R, v := d69Text(t, d69Recs)
	wantAll(t, txt, []string{
		"SCH LIVE · ledger 1,234 wallets",
		"  would-arms 5", "by mode live 2 log 3",
		"  LIVE: arms 1 (would-arms not armed: breaker 1), open 0 · ends filled 1 · tries 2 · landings 6042 1 ok 1 · failed 1",
		"  fills 1 (tx_behind median 12, <= 30 100%, later slot 0; W sold before 0) · W / L 1 / 0 · REALIZED +0.0040 SOL (1 known) · failed-try fees -0.000005 SOL (1; today -0.000005 SOL) · NET +0.0040 SOL (realized - failed fees) · exits tp 1",
		"in the run's NET: the SCH row +0.0060 SOL (rent back +0.0020 SOL)",
		"  budgets (LIVE -> back to LOG): fills 1 / 150 · failed-try fees today 0.0000 / 0.3 SOL · realized loss 0.0000 / 0.15 SOL · size 0.1 SOL, 12 tries / slot",
		"  STAGE-1 stops: (realized - failed fees) / fill +", " mSOL [wait 1 / 60] (stop < -2 after 60 fills) · median tx_behind of the last 2 h 12 over 1 fills [wait] (stop > 110, >= 5 fills, live >= that long)",
		"SCH " + mSCL[:8] + "  behind 12 tx, slot a+1  +0.0040 SOL (tp)",
		"engine's run_end dip69_sch: ",
	})
	if len(sec.Tones) != 0 {
		t.Errorf("no warning expected: %v\n%s", sec.Tones, txt)
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "live"`, `"live_arms": 1`, `"fee_failed": 5000`, `"realized": 4000000`, `"net": 3995000`, `"breaker": 1`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `SCH (key "sch"): LIVE`) || !strings.Contains(ctl, "log -> live") {
		t.Errorf("CONTROL:\n%s", ctl)
	}
	// the older tables name the SCH fill SCH (never T2): the v5 fill, the dip43 fill, the trade tag
	if f := v.V5.Fill(101, mSCL); f == nil || f.Kind != "SCH" {
		t.Errorf("v5 fill %+v", f)
	}
	if f := v.V5.Fill(100, mSCT2); f == nil || f.Kind != "T2" {
		t.Errorf("v5 T2 fill %+v", f)
	}
}

// THE RUN'S NET: an SCH fill + realized + rent back + a failed try's fee count in RUN P&L exactly as every other pre-send kind; its own
// row in P&L BY ARM KIND (named SCH), T2's row without it, the rows adding up to the pre-send total
func TestD69SCHNet(t *testing.T) {
	M := d52Model(t, d69Recs)
	v, ctx := d52View(M)
	const (
		t2Net  = 20000000 + 2039280
		schNet = 4000000 + 2039280 - 5000
	)
	if v.Total != t2Net+schNet || v.PS.Net != v.Total || v.PS.Fills != 2 || v.PS.FeeN != 1 || v.PS.Fees != 5000 {
		t.Fatalf("total %d (pre-send %d, fills %d, failed %d / %d), want %d", v.Total, v.PS.Net, v.PS.Fills, v.PS.FeeN, v.PS.Fees, t2Net+schNet)
	}
	rows, tot := v.KindRows()
	if len(rows) != 2 || rows[0].Kind != "t2" || rows[1].Kind != "sch" || rows[1].Name != "SCH" {
		t.Fatalf("rows %+v", rows)
	}
	t2, sc := rows[0], rows[1]
	if sc.Fills != 1 || sc.Wins != 1 || sc.Real != 4000000 || sc.Rent != 2039280 || sc.Fees != 5000 || sc.FeeN != 1 || sc.Net != schNet || sc.Sent != 2 || sc.Arms != 1 {
		t.Errorf("SCH row %+v", sc)
	}
	if t2.Fills != 1 || t2.Real != 20000000 || t2.Fees != 0 || t2.Net != t2Net || t2.Sent != 1 {
		t.Errorf("T2 row %+v", t2)
	}
	if t2.Net+sc.Net != tot.Net || tot.Net != v.Total {
		t.Fatalf("rows %d + %d != total %d (run %d)", t2.Net, sc.Net, tot.Net, v.Total)
	}
	// SCH's arm / disarm are its own (never T2's counters)
	if v.PS.Armed != 1 || v.PS.Disarms.Get("filled") != 1 {
		t.Errorf("T2 armed %d disarms filled %d", v.PS.Armed, v.PS.Disarms.Get("filled"))
	}
	tags := map[string]string{}
	for _, tr := range v.Trades {
		tags[tr.Mint] = KindTag(tr)
	}
	if tags[mSCL] != "SCH" || tags[mSCT2] != "T2" {
		t.Fatalf("tags %v", tags)
	}
	txt := SnapshotText(v, ctx, 110)
	var pnl []string
	for _, l := range strings.Split(txt, "\n") {
		if strings.Contains(l, "RUN P&L") {
			pnl = append(pnl, l)
		}
	}
	if len(pnl) != 1 || !strings.HasPrefix(pnl[0], "RUN P&L   +0.0281 SOL") {
		t.Fatalf("RUN P&L lines %q", pnl)
	}
	wantAll(t, txt, []string{"SCH       +0.0060 SOL", "1 fills, 1 wins | realized +0.0040, rent back +0.0020, failed tries -0.0000 (1)", "dip52     P&L BY ARM KIND",
		"dip52     SCH (dip69", "SCH " + mSCL[:8]})
	// the same journal without SCH's own records (sch_* / presend_sch_*): the NET does not move (the block is display only)
	var noOwn []string
	for _, r := range d69Recs {
		if !strings.Contains(r, `"ev":"sch_`) && !strings.Contains(r, `"ev":"presend_sch_`) {
			noOwn = append(noOwn, r)
		}
	}
	if v2, _ := d52View(d52Model(t, noOwn)); v2.Total != v.Total {
		t.Fatalf("SCH's own records moved the run P&L: %d vs %d", v2.Total, v.Total)
	}
}

// the first read said "live": HELD at log (a refusal record, then off -> log); writing log then live releases it
func TestD69SCHHeld(t *testing.T) {
	recs := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		`{"dip69":true,"err":"held","ev":"presend_live_ledger_mode","kept":"log","key":"sch","ok":false,"path":"/x/ctl.json","t":1795012346100000000}`,
		`{"dip69":{"sch":{"sch":"log",` + schKeysDef + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012346100000001,"was":{"dip69":{"sch":{"sch":"off",` + schKeysDef + `}}}}`,
		`{"dip69":true,"err":"\"sch_k\": 0 (an integer 1..64)","ev":"presend_live_ledger_mode","key":"sch_k","ok":false,"path":"/x/ctl.json","t":1795012346200000000}`,
	}
	txt, sec, R, _ := d69Text(t, recs)
	wantAll(t, txt, []string{"SCH LOG (live HELD at log: write \"log\", then \"live\") · ledger NOT loaded (nothing arms)", "REFUSED 1 (last sch_k: \"sch_k\": 0 (an integer 1..64))"})
	if sec.Tones[0] != "warn" {
		t.Errorf("no ledger: warn %v", sec.Tones)
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, "REFUSED (held), stays log") {
		t.Errorf("CONTROL:\n%s", ctl)
	}
	recs = append(recs, `{"dip69":{"sch":{"sch":"live",`+schKeysDef+`}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012400000000000,"was":{"dip69":{"sch":{"sch":"log",`+schKeysDef+`}}}}`)
	txt, _, _, _ = d69Text(t, recs)
	if !strings.HasPrefix(txt, "SCH LIVE · ledger NOT loaded") || strings.Contains(txt, "HELD") {
		t.Errorf("released:\n%s", txt)
	}
	// a ledger file the engine refused, the old one in use
	recs = append(recs, `{"err":"/root/dip/sch_ledger.json: bad row","ev":"sch_ledger","in_use":true,"ok":false,"t":1795012401000000000}`)
	txt, _, _, _ = d69Text(t, recs)
	if !strings.Contains(txt, "ledger NOT loaded (/root/dip/sch_ledger.json: bad row), the old one stays") {
		t.Errorf("ledger refused:\n%s", txt)
	}
}

// a budget and a stage-1 stop: back to LOG (held), warned; the events listed; a later "live" clears it
func TestD69SCHBudgetStop(t *testing.T) {
	live := d69Recs[:len(d69Recs)-2] // without the last status / run_end
	recs := append(append([]string{}, live...),
		`{"ev":"sch_budget","fills":1,"name":"SCH","stage1_stop":false,"t":1795098900000000000,"what":"realized -0.1500 SOL <= -0.1500","why":"sch_loss_cap"}`,
		`{"budget":"sch_loss_cap","dip69":{"sch":{"sch":"log"}},"ev":"presend_live_ledger_mode","ok":true,"t":1795098900000000001,"was":{"dip69":{"sch":{"sch":"live"}}}}`)
	txt, sec, R, _ := d69Text(t, recs)
	wantAll(t, txt, []string{"SCH LOG BUDGET sch_loss_cap (realized -0.1500 SOL <= -0.1500): back to LOG, held",
		"  budget / stop events: ", " BUDGET sch_loss_cap (realized -0.1500 SOL <= -0.1500)"})
	if sec.Tones[0] != "warn" {
		t.Errorf("budget: tone %v", sec.Tones)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, `SCH (key "sch"): LOG`) || !strings.Contains(ctl, "live -> log") {
		t.Errorf("CONTROL after the budget:\n%s", ctl)
	}
	// log, then live: the budget is gone; then a stage-1 stop (the engine's status says it too)
	recs = append(recs,
		`{"dip69":{"sch":{"sch":"live",`+schKeys+`}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795098950000000000,"was":{"dip69":{"sch":{"sch":"log",`+schKeys+`}}}}`)
	txt, _, _, _ = d69Text(t, recs)
	if !strings.HasPrefix(txt, "SCH LIVE · ") || strings.Contains(strings.SplitN(txt, "\n", 2)[0], "BUDGET") {
		t.Errorf("after live again:\n%s", txt)
	}
	recs = append(recs,
		`{"ev":"sch_budget","fills":60,"name":"SCH","stage1_stop":true,"t":1795099000000000000,"what":"(realized - failed-try fees) / fill -2.50 mSOL < -2 after 60 fills","why":"sch_stop_mean"}`,
		`{"budget":"sch_stop_mean","dip69":{"sch":{"sch":"log"}},"ev":"presend_live_ledger_mode","ok":true,"t":1795099000000000001,"was":{"dip69":{"sch":{"sch":"live"}}}}`)
	txt, sec, _, _ = d69Text(t, recs)
	wantAll(t, txt, []string{"SCH LOG STAGE-1 STOP sch_stop_mean ((realized - failed-try fees) / fill -2.50 mSOL < -2 after 60 fills): back to LOG, held",
		" STAGE-1 STOP sch_stop_mean ("})
	if sec.Tones[0] != "warn" {
		t.Errorf("stop: tone %v", sec.Tones)
	}
	// a newer status without a budget wins over an older budget record (the engine cleared it)
	recs = append(recs, strings.Replace(strings.Replace(d69Recs[len(d69Recs)-2], `"t":1795098830000000000`, `"t":1795099100000000000`, 1), `"mode":"live"`, `"mode":"log"`, 1))
	txt, _, _, _ = d69Text(t, recs)
	if strings.Contains(strings.SplitN(txt, "\n", 2)[0], "STOP") {
		t.Errorf("the newer status has no budget:\n%s", txt)
	}
}

// the stage-1 stop lines from the records: 60 fills losing 3 mSOL each -> the mean stop; 5 fills > 110 tx behind in the last 2 h of
// a run live for 3 h -> the landing stop; the budgets: 150 fills, the fee cap of the day, the loss cap reached
func TestD69SCHStopsAndBudgets(t *testing.T) {
	recs := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		`{"dip69":{"sch":{"sch":"live",` + schKeys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012346100000000,"was":{"dip69":{"sch":{"sch":"log",` + schKeys + `}}}}`,
	}
	t0 := int64(1795012400000000000)
	for i := 0; i < 150; i++ {
		w := 1000 + i
		ti := t0 + int64(i)*72e9 // 150 fills over 3 h
		mint := fmt.Sprintf("MintST%03dAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", i)
		tb := `150`
		if i%7 == 0 {
			tb = `null`
		}
		recs = append(recs,
			fmt.Sprintf(`{"dry":false,"en_slot":12,"ev":"presend_live_arm","k":12,"kind":"sch","mint":"%s","sch":{"sid":%d},"spend":100000000,"t":%d,"w":%d}`, mint, i+1, ti, w),
			fmt.Sprintf(`{"dry":false,"ev":"presend_attempt","kind":"sch","mint":"%s","path":"lane-a","sig":"F%d","t":%d,"w":%d}`, mint, i, ti+1, w),
			fmt.Sprintf(`{"ack":200,"ev":"presend_attempt_land","fee":2100000,"kind":"sch","path":"lane-a","res":"6042","sig":"F%d","t":%d,"w":%d}`, i, ti+2, w),
			fmt.Sprintf(`{"ev":"presend_live_fill","kind":"sch","mint":"%s","sch":{"sid":%d,"slots_into_window":0,"tx_behind":%s,"w_sold_before":true},"sol_in":100000000,"spend":100000000,"t":%d,"tx_behind":%s,"w":%d}`,
				mint, i+1, tb, ti+3, tb, w),
			fmt.Sprintf(`{"ev":"presend_live_realized","kind":"sch","mint":"%s","pnl":-1000000,"t":%d,"w":%d}`, mint, ti+1e9, w)) // 1 s after its fill
	}
	txt, sec, _, v := d69Text(t, recs)
	wantAll(t, txt, []string{
		"  fills 150 (tx_behind median 150, <= 30 0%, later slot 22; W sold before 150)",
		"REALIZED -0.1500 SOL (150 known) · failed-try fees -0.315 SOL (150; today -0.315 SOL) · NET -0.4650 SOL",
		"  budgets (LIVE -> back to LOG): fills 150 / 150 · failed-try fees today 0.3150 / 0.3 SOL · realized loss 0.1500 / 0.15 SOL",
		" | REACHED",
		"  STAGE-1 stops: (realized - failed fees) / fill -3.10 mSOL [STOP] (stop < -2 after 60 fills) · median tx_behind of the last 2 h 150 over 100 fills [STOP]",
	})
	n := 0
	for i, l := range sec.Lines {
		if strings.Contains(l, "REACHED") || strings.Contains(l, "[STOP]") {
			n++
			if sec.Tones[i] != "warn" {
				t.Errorf("line %d not warned: %s", i, l)
			}
		}
	}
	if n != 2 {
		t.Errorf("warned lines %d:\n%s", n, txt)
	}
	// 5 recent SCH trades, newest first
	if c := strings.Count(txt, "    "+T12(float64(t0+149*72e9+3), true)); c != 1 || strings.Count(txt, "  SCH MintST") != d69Recent {
		t.Errorf("recent trades:\n%s", txt)
	}
	// the NET: every fill / realized / failed fee in the run's total
	if v.Total != -150*1000000-150*2100000 {
		t.Fatalf("total %d", v.Total)
	}
}

// the engine's log lines alone (no SCH record): the block with the status line; the budget line is an important one
func TestD69SCHLogLines(t *testing.T) {
	M := NewModel(0, 100)
	M.FeedLog([][]byte{
		[]byte("SCH status: LOG | ledger 1234 wallets | crossings 10 ledger 2 | would-arms 2 (300/day) skips bag 1 | ended 1: W's >=50% sell in window 1 (100%), W sold after arm in window 1 | would-fills 1 paper +0.0010 SOL at 0.10 (+0.0080 at T2 size, +8.0 mSOL/fill) | STAGE-0 arms/day 300 [ok] W in window 100% [ok] paper +8.0 of 12.4 mSOL/fill n 1 [wait]"),
		[]byte("  SCH BUDGET REACHED (sch_fee_cap: failed-try fees today (12-08) 0.3000 >= 0.3000 SOL): back to LOG (open positions still exit); write \"sch\": \"log\", then \"live\" to resume"),
		[]byte("  SCH LEDGER loaded: 1234 wallets (812 pass the rule in force), built 2026-11-17, 6 days (/root/dip/sch_ledger.json)"),
	})
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d69sch")
	if sec == nil || !R.Any52 {
		t.Fatalf("no block from the lines (Any52 %v)", R.Any52)
	}
	txt := strings.Join(sec.Lines, "\n")
	wantAll(t, txt, []string{"SCH OFF · LEDGER loaded: 1234 wallets", "  the engine's last status line: SCH status: LOG | ledger 1234 wallets",
		"  the engine's line: SCH BUDGET REACHED (sch_fee_cap"})
	imp := false
	for i := 0; i < M.LogImp.Len(); i++ {
		imp = imp || strings.Contains(M.LogImp.At(i).Text, "SCH BUDGET REACHED")
	}
	if !imp {
		t.Error("the budget line is not in the important list")
	}
}

// a run without SCH: no block, nothing new anywhere; the kind helpers
func TestD69SCHAbsentAndKinds(t *testing.T) {
	M := d52Model(t, d52Recs)
	v, _ := d52View(M)
	if R := M.D52.Report(v, M); d52Sec(R, "d69sch") != nil || M.D52.d69 != nil {
		t.Fatal("an SCH block on a run without SCH")
	}
	for k, w := range map[string]string{"sch": "SCH", "rearm": "RA", "RA": "RA", "": "T2", "t2": "T2", "predl7": "T2", "mc1": "T2"} {
		if laneKind(k) != w {
			t.Errorf("laneKind(%q) = %q, want %q", k, laneKind(k), w)
		}
	}
	if KindName("sch") != "SCH" || d63Arm("sch") != "sch" || d63ArmIx("sch") != 12 || d63Arm("predl7") != "pd7" || d63Arm("mc1") != "t2" {
		t.Errorf("names: %q %q %d", KindName("sch"), d63Arm("sch"), d63ArmIx("sch"))
	}
}

// the Filters tab: an SCH window's withheld sends (the engine's T2-path gate record says "T2") are the SCH window's (no shadow, no paper)
func TestD69SCHFilters(t *testing.T) {
	recs := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		`{"dry":false,"en_slot":4012,"ev":"presend_live_arm","k":12,"kind":"sch","mint":"MintBD1","sch":{"sid":1},"spend":100000000,"t":1795012350000000000,"w":201}`,
		`{"depth":1,"ev":"presend_live_botdepth_withheld","first":true,"kind":"T2","min":3,"mint":"MintBD1","n":0,"slot":4004,"slots":100,"t":1795012350100000000,"w":201}`,
		`{"ev":"presend_live_disarm","kind":"sch","mint":"MintBD1","t":1795012351000000000,"w":201,"why":"expired"}`,
		`{"ev":"presend_live_arm","mint":"MintBD2","trig":{"mint":"MintBD2","sig":"TrigBD2","pct":7.0,"sol":2.0},"t":1795012360000000000,"w":202}`,
		`{"depth":1,"ev":"presend_live_botdepth_withheld","first":true,"kind":"T2","min":3,"mint":"MintBD2","n":0,"slot":5004,"slots":100,"t":1795012360100000000,"w":202}`,
	}
	M := d52Model(t, recs)
	v, _ := d52View(M)
	kinds := map[string]string{}
	for _, it := range v.Filt.Items {
		if it.Filter == "botdepth_live" {
			kinds[it.Mint] = it.Kind
		}
	}
	if kinds["MintBD1"] != "SCH" || kinds["MintBD2"] != "T2" {
		t.Fatalf("botdepth items %v", kinds)
	}
	for _, r := range v.Filt.Rows {
		if r.Key == "botdepth_live" && !strings.Contains(r.Note, "1 T2 shadow never filled, 1 SCH = no shadow)") {
			t.Errorf("note %q", r.Note)
		}
	}
}
