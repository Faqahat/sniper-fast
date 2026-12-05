package core

import (
	"strings"
	"testing"
)

// dip63: lines and records in the engine's own formats (src/bin/snipe_engine/sendctl.rs line / json, pssend63.rs records and status63,
// pf1ctl.rs apply / budget_check / files, ps63_pf1.rs pf1_status / pf1_paper, ps62k.rs v62_status / v62_exit_apply).

const d63ProfRec = `{"ev":"send_profiles","id":"1a2b3c4d5e6f7081","names":["carpet36","lean12","pf1_base"],"ok":true,"path":"/root/dip/send_profiles.json","profiles":{` +
	`"carpet36":{"copies":12,"cu_limit":90000,"cu_price":{"ladder":{"dist":"log","levels":12,"max":600000,"min":10000,"top":[280000,0.25]}},"deadline_slots":1,"front":0,"intents":3,"k":36,"lanes":[{"lane":"helius-ps","tip":null,"w":2},{"lane":"zslot-ps","tip":2000000,"w":1}],"loaded_data_limit":null,"max_per_sec":200,"setup_lane":"staked-rpc","shape":"v3","use":"presend"},` +
	`"lean12":{"copies":4,"cu_limit":60000,"cu_price":{"fixed":90000},"deadline_slots":1,"front":0,"intents":3,"k":12,"lanes":[{"lane":"helius-ps","tip":null,"w":1}],"loaded_data_limit":null,"max_per_sec":100,"setup_lane":"staked-rpc","shape":"lean","use":"presend"},` +
	`"pf1_base":{"copies":1,"cu_limit":110000,"cu_price":{"fixed":50000},"deadline_slots":1,"front":0,"intents":12,"k":12,"lanes":[{"lane":"helius-ps","tip":null,"w":1}],"loaded_data_limit":null,"max_per_sec":100,"setup_lane":"staked-rpc","shape":"v3","use":"presend"}},"t":1795012346100000000}`

const d63Status = `  DIP status: tokens 10 dumps 60 in-envelope 29 picks 7 fired 3 closed 2 open 0 slot 462675083 skipped {} | PRESEND LIVE: triggers 359 armed 151 (now 0) skips {"quiet": 34} | fills 47/0 (late 3 unexpected 0) exits 47 closed 47 unsold 0 | failed-attempt fees 0.036531/1.000000 SOL, fill fees 0.000241, tips 0.009400 | DIP62K list 42 wallets (reloads 1), live size 0.200 SOL, live exits pd7v6 1 / pd7v4 1 slots (dip63 keys) | PD7-V6 LOG: arms 0 results {} | paper row 10: 0 fills +0.0000 (x0.8 +0.0000) | live windows 0 fills 0 skips {} | PD7-V4 LOG: arms 0 results {} | paper row 10: 0 fills +0.0000 (x0.8 +0.0000) | live windows 0 fills 0 skips {} | SEND63 setups 2 ok 1 failed 1 unseen 0 lean 1 | setup fees 0.000331 close fees 0.000025 SOL | SEND dip63: profiles 3 id 1a2b3c4d | arms pf1 A/B [pf1_base, lean12, carpet36], regular react1 | HELD t2 | tries/rate_skip/landed/fills pf1/base#0 24/0/20/2, pf1/carpet36#2 360/12/300/3, pf1/lean12#1 96/0/80/1 setups 2, regular/react1 3/0/3/1 | lock: peak +0.4677, floor -0.1823 (0.6500 give-back), run PnL +0.3479`

var d63SendLines = []string{
	`  SEND PROFILES loaded: 3 profiles [carpet36, lean12, pf1_base] id 1a2b3c4d (/root/dip/send_profiles.json)`,
	`  PRESEND LIVE LEDGER MODES dip63: "send_t2" is HELD (present at the first read): "lean12" stays on base until the key reads "base" (or is removed), then is written again`,
	`  PRESEND LIVE LEDGER MODES dip63: "send_pf1_ab" REFUSED (profile "lean12" has the lean shape: lean profiles are refused until "send_lean_ok": true (the lean shape's on-chain checks are not simulated yet: PART1.md section 3)): the old value stays`,
	`  PRESEND LIVE LEDGER MODES dip63: send_lean_ok false -> true, send_pf1_ab null -> ["pf1_base","lean12","carpet36"] (/root/dip/ledger_control_r124.json) | pf1 A/B [pf1_base (v3, k 12 = 12x1, 1 lane(s)), lean12 (lean, k 12 = 3x4, 1 lane(s)), carpet36 (v3, k 36 = 3x12, 2 lane(s))] [LIVE: a pre-send window takes its profile when the sender first sees it and keeps it to its end; a reactive buy takes it at its fire]`,
	d63Status,
}

var d63SendRecs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	d63ProfRec,
	`{"ev":"presend_live_ledger_mode","ok":false,"key":"send_t2","err":"held","kept":"base","path":"/root/dip/ledger_control_r124.json","dip63":true,"t":1795012346200000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip63":{"send_lean_ok":true,"send_pf1_ab":["pf1_base","lean12","carpet36"]},"was":{"dip63":{"send_lean_ok":false,"send_pf1_ab":null}},"path":"/root/dip/ledger_control_r124.json","t":1795012347000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip63":{"pd7v4_exit_slots":1},"was":{"dip63":{"pd7v4_exit_slots":2}},"path":"/root/dip/ledger_control_r124.json","t":1795012347100000000}`,
	// a lean window (w 501, cell 1): its setup, the setup's landing, a failed lean try, the fill (next slot), its realized
	`{"cu":60000,"cu_price":90000,"deadline":108,"ev":"presend_live_setup","fee":110400,"kind":"pf1","mint":"MintL","setup":true,"shape":"lean","sp":"lean12","sp_cell":1,"t":1795012350000000000,"tip":100000,"w":501}`,
	`{"ev":"presend_attempt_land","fee":110400,"kind":"setup","mint":"MintL","n":0,"res":"ok","setup":true,"shape":"lean","sp":"lean12","sp_cell":1,"t_send":1795012350000000000,"via":"rpc","w":501}`,
	`{"ev":"presend_attempt_land","fee":10400,"kind":"pf1","lean_res":"filled","mint":"MintL","n":3,"res":"ata_exists","shape":"lean","sp":"lean12","sp_cell":1,"t_send":1795012350100000000,"w":501}`,
	`{"ev":"presend_live_fill","kind":"pf1","mint":"MintL","pf1":{"tx_behind_sell":null},"shape":"lean","slot":101,"sp":"lean12","sp_cell":1,"spend":50000000,"t":1795012350200000000,"trig":{"idx":30,"slot":100,"src":"arm"},"tx_behind":null,"w":501}`,
	`{"ev":"presend_live_realized","kind":"pf1","mint":"MintL","pnl":-2000000,"shape":"lean","sp":"lean12","sp_cell":1,"w":501}`,
	// the carpet (w 502, cell 2): two failed tries, two fills (7 and 25 behind the sell), one realized
	`{"ev":"presend_attempt_land","fee":14000,"kind":"pf1","mint":"MintC","n":1,"res":"6042","sp":"carpet36","sp_cell":2,"t_send":1795012351000000000,"w":502}`,
	`{"ev":"presend_attempt_land","fee":16000,"guard_abort":{"kind":"x"},"kind":"pf1","mint":"MintC","n":2,"res":"deadline","sp":"carpet36","sp_cell":2,"t_send":1795012351000000000,"w":502}`,
	`{"ev":"presend_attempt_land","fee":0,"kind":"pf1","mint":"MintC","n":3,"res":"ok","sp":"carpet36","sp_cell":2,"t_send":1795012351000000000,"w":502}`,
	`{"ev":"presend_live_fill","kind":"pf1","mint":"MintC","slot":200,"sp":"carpet36","sp_cell":2,"spend":50000000,"t":1795012351100000000,"trig":{"idx":20,"slot":200,"src":"arm"},"tx_behind":7,"w":502}`,
	`{"ev":"presend_live_realized","kind":"pf1","mint":"MintC","pnl":12000000,"sp":"carpet36","sp_cell":2,"w":502}`,
	`{"ev":"presend_live_fill","kind":"pf1","mint":"MintC2","slot":300,"sp":"carpet36","sp_cell":2,"spend":50000000,"t":1795012352100000000,"trig":{"idx":20,"slot":300,"src":"arm"},"tx_behind":25,"w":503}`,
	// a base cell of the A/B (w 504) and a plain T2 fill once profiles loaded (tx_behind on every fill)
	`{"ev":"presend_live_fill","kind":"pf1","mint":"MintB","slot":400,"sp":"base","sp_cell":0,"spend":50000000,"t":1795012353100000000,"trig":{"idx":5,"slot":400,"src":"arm"},"tx_behind":3,"w":504}`,
	`{"ev":"presend_live_realized","kind":"pf1","mint":"MintB","pnl":4000000,"w":504}`,
	`{"ev":"presend_live_fill","mint":"MintT","slot":500,"spend":400000000,"t":1795012354100000000,"trig":{"idx":50,"slot":500,"src":"cross"},"tx_behind":40,"w":505}`,
	`{"ev":"presend_live_realized","mint":"MintT","pnl":-1000000,"w":505}`,
	// a file refused later: the old one stays
	`{"ev":"send_profiles","ok":false,"err":"profile \"x\": \"cu_limit\" is required","path":"/root/dip/send_profiles.json","kept":"1a2b3c4d5e6f7081","t":1795012355000000000}`,
	`{"ev":"run_end","send_profiles":{"path":"/root/dip/send_profiles.json","id":"1a2b3c4d5e6f7081","names":["carpet36","lean12","pf1_base"],"assign":{"t2":"base","pf1":{"ab":["pf1_base","lean12","carpet36"]},"regular":"react1"},"held":["t2"],"lean_ok":true,"counts":{"pf1/carpet36#2":{"tries":400,"rate_skip":12,"landed":330,"fills":3,"setups":0}}}}`,
}

func d63Model(t *testing.T, lines, recs []string) *Model {
	M := NewModel(0, 100)
	feedStrs(M, lines...)
	var ls [][]byte
	for _, r := range recs {
		ls = append(ls, []byte(r))
	}
	M.FeedJSONL(ls)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	return M
}

func TestD63SendProfiles(t *testing.T) {
	M := d63Model(t, append(append([]string{}, r36Start...), d63SendLines...), d63SendRecs[:len(d63SendRecs)-2])
	v, ctx := d52View(M)
	if v.D52 == nil || !v.D52.Any52 {
		t.Fatalf("no dip52 report")
	}
	sec := d52Sec(v.D52, "send63")
	if sec == nil {
		t.Fatalf("no SEND PROFILES block")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"file: 3 profiles [carpet36, lean12, pf1_base] id 1a2b3c4d (/root/dip/send_profiles.json)",
		"carpet36: v3, k 36 = 3 x 12, CU 90,000 x ladder 10,000..600,000 (12 log), lanes helius-ps:2 zslot-ps:1 (tip 2,000,000), deadline +1, 200/s",
		"lean12: lean, k 12 = 3 x 4, CU 60,000 x 90,000",
		"assignments now: pf1 A/B [pf1_base, lean12, carpet36], regular react1", "HELD t2",
		"send_lean_ok TRUE",
		"lean setups 2 (ok 1, failed 1, unseen 0)", "windows turned lean 1", "setup fees 0.000331, close fees 0.000025 SOL",
		"arm/profile[#cell]",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	row := func(k string) string {
		for _, l := range sec.Lines {
			if strings.HasPrefix(l, k+" ") {
				return strings.Join(strings.Fields(l), " ")
			}
		}
		t.Fatalf("no row %q:\n%s", k, txt)
		return ""
	}
	// pf1/carpet36#2: the counters (status part), 3 fills (engine), tx p50 of [7, 25] = 25, <=10 1 of 2, <=30 2 of 2, next 0%,
	// bill 14,000 + 16,000, realized +0.012, net +0.01197
	if r := row("pf1/carpet36#2"); r != "pf1/carpet36#2 360 12 300 3 25 50% 100% 0% 0.0000 +0.0120 +0.0120" {
		t.Errorf("carpet row %q", r)
	}
	S := M.D52.d63.send
	if c := S.rows["pf1/carpet36#2"]; c.bill != 30000 || c.failN != 2 || c.real != 12000000 || len(c.tb) != 2 {
		t.Errorf("carpet %+v", c)
	}
	// pf1/lean12#1: the fill in the next slot, the failed lean try + the setup in the bill, realized -0.002
	if c := S.rows["pf1/lean12#1"]; c.next != 1 || c.bill != 110400+10400 || c.setupN != 1 || c.failN != 1 || c.real != -2000000 || c.cnt[4] != 2 {
		t.Errorf("lean %+v", c)
	}
	d := G.Dash
	if r := row("pf1/lean12#1"); !strings.Contains(r, "96 0 80 1 "+d+" 0% 0% 100% 0.0001 -0.0020 -0.0021 setups 2") {
		t.Errorf("lean row %q", r)
	}
	if r := row("pf1/base#0"); !strings.HasPrefix(r, "pf1/base#0 24 0 20 2 3 100% 100% 0%") || !strings.Contains(r, "+0.0040") {
		t.Errorf("base cell row %q", r)
	}
	// a plain base row: no counters, no bill / net (its tries were not read)
	if r := row("t2/base"); r != "t2/base "+d+" "+d+" "+d+" 1 40 0% 0% 0% "+d+" -0.0010 "+d {
		t.Errorf("t2 base row %q", r)
	}
	if r := row("regular/react1"); !strings.Contains(r, "regular/react1 3 0 3 1") || !strings.Contains(r, "(reactive)") {
		t.Errorf("reactive row %q", r)
	}
	// the rows in the engine's arm order
	iT2, iPF := strings.Index(txt, "\nt2/base"), strings.Index(txt, "\npf1/base#0")
	iReg := strings.Index(txt, "\nregular/react1")
	if !(iT2 < iPF && iPF < iReg) {
		t.Errorf("order t2 %d pf1 %d regular %d", iT2, iPF, iReg)
	}
	for _, w := range []string{`"send_pf1_ab" REFUSED (profile "lean12" has the lean shape`, `"send_t2" is HELD`, "SEND PROFILES loaded: 3 profiles"} {
		if !strings.Contains(txt, w) {
			t.Errorf("events lack %q:\n%s", w, txt)
		}
	}
	// the PD7 block's exit keys (the status part's "live exits", the dip63 key record)
	pd := d52Sec(v.D52, "d62l")
	if pd == nil || !strings.Contains(strings.Join(pd.Lines, "\n"), "PD7 VARIANTS: live exits pd7v6 1 / pd7v4 1 slots after the fill (dip63 keys; absent = 1 / 2") {
		t.Fatalf("PD7 exits: %+v", pd)
	}
	snap := SnapshotText(v, ctx, 200)
	for _, w := range []string{"dip52     SEND PROFILES (dip63", "          file: 3 profiles", "dip52     dip62i..l"} {
		if !strings.Contains(snap, w) {
			t.Errorf("snapshot lacks %q", w)
		}
	}
	js := strings.Join(strings.Fields(SnapshotJSON(v, ctx, nil)), "") // whitespace out (the dump is indented)
	for _, w := range []string{`"send63":`, `"pf1/carpet36#2":`, `"lean_ok":true`, `"pd7v_exit_slots":{"pd7v6":1,"pd7v4":1}`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %q", w)
		}
	}
	// the refused file, then run_end (the engine's final counters)
	M.FeedJSONL([][]byte{[]byte(d63SendRecs[len(d63SendRecs)-2]), []byte(d63SendRecs[len(d63SendRecs)-1])})
	v, _ = d52View(M)
	sec = d52Sec(v.D52, "send63")
	txt = strings.Join(sec.Lines, "\n")
	if !strings.Contains(txt, `NOW REFUSED: profile "x": "cu_limit" is required; the old profiles stay`) || sec.Tones[0] != "warn" {
		t.Errorf("refused file:\n%s", txt)
	}
	if r := row("pf1/carpet36#2"); !strings.HasPrefix(r, "pf1/carpet36#2 400 12 330 3") {
		t.Errorf("run_end counts %q", r)
	}
	// with the value list on: the exits go on its line
	M.FeedJSONL([][]byte{[]byte(`{"ev":"presend_live_pd7v_list","ok":true,"n":42,"was":0,"path":"/x/v.json","list":{},"start":true,"t":1795012346100000000}`)})
	v, _ = d52View(M)
	pd = d52Sec(v.D52, "d62l")
	if l := strings.Join(pd.Lines, "\n"); !strings.Contains(l, "PD7 VALUE LIST: 42 wallets") || !strings.Contains(l, "(their P&L: the PD7V6 / PD7V4 rows) "+G.Sep+" live exits pd7v6 1 / pd7v4 1 slots") ||
		strings.Contains(l, "PD7 VARIANTS:") {
		t.Errorf("PD7 line with the list:\n%s", l)
	}
}

const d63PF1Paper = `PF1 status: mode paper | creates 41394 (failed 1228) scored 25568 would-arm 253 arms paper 120 live 0 | windows open 0 paper open 2 | tries 0 dry 0 | fills 0 (late 0) landing tx_behind median - <=10 0% <=30 0% next-slot 0 no-sell 0 | paper rows 118 (sold 110, row 10 fills 64 sum x1.0/x0.8/x0.6 +0.4210/+0.2100/+0.0050 SOL) | real P&L +0.0000 SOL (0 results) closed 0 unsold 0 | budgets fills 0/400 realized +0.0000 (cap -0.2500, 0 results) fees today 0.0000/0.8000 fees 0.0000/2.5000 SOL | keys size 0.050 k 12 tau 0.03582 min_dev 1 windows 2 after_sell 2 window 60 drop 0.075 exit 1 max_age 600s | payer table age 74 s (last_slot 477200000) | model 3f2a1b9c (PF1-SELF-20261205) | why {"below_tau": 2949, "dev_buy": 11868, "mayhem": 21913} | gates {"max_windows": 3}`

const d63PF1Live = `PF1 status: mode log (live HELD) | creates 52000 (failed 1500) scored 32000 would-arm 313 arms paper 150 live 40 | windows open 1 paper open 2 | tries 4320 dry 0 | fills 12 (late 0) landing tx_behind median 9 <=10 55% <=30 82% next-slot 2 no-sell 1 | paper rows 148 (sold 139, row 10 fills 80 sum x1.0/x0.8/x0.6 +0.5000/+0.2500/+0.0100 SOL) | real P&L +0.0123 SOL (11 results) closed 12 unsold 0 | budgets fills 12/400 realized +0.0123 (cap -0.2500, 11 results) fees today 0.8001/0.8000 fees 0.9400/2.5000 SOL BUDGET REACHED: fee_cap_day | keys size 0.050 k 12 tau 0.03000 (key) min_dev 1 windows 2 after_sell 2 window 60 drop 0.075 exit 1 max_age 600s | payer table age 905 s (last_slot 477250000) | model 3f2a1b9c (PF1-SELF-20261205) | why {"below_tau": 3500} | not sent pf1_position_open 40, rate_global 2`

func d63Runtime(n int) []string {
	out := make([]string, n)
	for i := range out {
		out[i] = "RUNTIME lag 60s n=1 p50=1.0ms p99=2.0ms max=3.0ms"
	}
	return out
}

func TestD63PF1(t *testing.T) {
	lines := append([]string{}, r36Start...)
	lines = append(lines,
		`  PRESEND LIVE LEDGER MODES dip63: pf1 "off" -> "log" (/root/dip/ledger_control_r124.json) | PF1 LOG: every create scored (pf1_decision), nothing sent`,
		`  PF1 MODEL loaded: /root/dip/pf1_model.json ({"built_utc":"2026-12-05T00:10:00Z","features":54,"hour_tz_offset_s":18000,"id":"3f2a1b9c","label":"self","name":"PF1-SELF-20261205","nodes":9000,"pkl_sha256":"ab","selftest":{"bit_identical":64,"max_diff":0.0,"rows":64},"tau":0.03582,"train_days":["11-26"],"trees":300})`,
		`  PF1 PAYER TABLE loaded: /root/dip/pf1_payers.json ({"built_unix":1795012000,"built_utc":"2026-12-05T00:12:00Z","columns":43,"id":"77aa00bb","last_slot":477200000,"last_unix":1795011990,"payers":15507})`,
		`  PRESEND LIVE LEDGER MODES dip63: pf1 "log" -> "paper" (/root/dip/ledger_control_r124.json) | PF1 PAPER: scored + paper windows (the creator's first sell, rows 5/10/20/40/80/next at 0.050 SOL); nothing sent`,
		strings.Replace(strings.Replace(d63PF1Paper, "would-arm 253", "would-arm 200", 1), "creates 41394", "creates 30000", 1))
	lines = append(lines, d63Runtime(60)...)
	lines = append(lines, d63PF1Paper,
		`  PRESEND LIVE LEDGER MODES dip63: "pf1_k" REFUSED ("pf1_k": 100 (an integer 1..64)): the old value stays`)
	recs := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		`{"ev":"pf1_files","which":"payers","ok":true,"path":"/root/dip/pf1_payers.json","meta":{"built_unix":1795012100,"built_utc":"2026-12-05T00:14:00Z","columns":43,"id":"77aa00cc","last_slot":477210000,"last_unix":1795012090,"payers":15600},"err":null,"in_use":"77aa00cc","t":1795012350000000000}`,
		`{"ev":"pf1_decision","kind":"pf1","mode":"paper","mint":"M1","raw":0.04,"would_arm":true,"why":null,"t":1795012350000000000}`,
		`{"ev":"pf1_paper","kind":"pf1","paper":1,"w":null,"mint":"M1","create_slot":10,"raw":0.04,"tau":0.03582,"result":"sell","sizes":[0.05,1.0],"fills":{"5|0.05":{"fill":true,"place":3,"pnl":[0.002,0.001,0.0],"followers":4,"slot":15},"10|0.05":{"fill":true,"place":9,"pnl":[0.004,0.002,-0.001],"followers":2,"slot":15},"next|0.05":{"fill":false,"why":"price"},"10|1":{"fill":true,"place":9,"pnl":[0.08,0.04,-0.02],"followers":2,"slot":15}},"t":1795012351000000000}`,
		`{"ev":"pf1_paper","kind":"pf1","paper":2,"w":null,"mint":"M2","create_slot":20,"raw":0.05,"tau":0.03582,"result":"no_sell","sizes":[0.05,1.0],"fills":{"5|0.05":{"fill":false,"why":"no_sell"},"10|0.05":{"fill":false,"why":"no_sell"}},"t":1795012352000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":false,"key":"pf1_k","err":"\"pf1_k\": 100 (an integer 1..64)","path":"/root/dip/ledger_control_r124.json","dip63":true,"t":1795012353000000000}`,
	}
	M := d63Model(t, lines, recs)
	v, ctx := d52View(M)
	sec := d52Sec(v.D52, "pf1")
	if sec == nil {
		t.Fatalf("no PF1 block")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"mode PAPER", "model 3f2a1b9c (PF1-SELF-20261205, self) tau 0.03582 [300 trees, 54 inputs]", "payer table 15,600 payers, 43 columns, age 74 s (last_slot 477200000)",
		"creates 41,394 (failed 1,228)", "scored 25,568", "would-arm 253 (~1272/day)", "arms paper 120, live 0",
		"windows open 0 (paper 2)", "tries 0 (dry 0)", "fills 0 (late 0)", "landing (tx behind the creator's first sell): median -",
		"paper windows 118 (sold 110)", "row 10 fills 64, sum x1.0 +0.4210 / x0.8 +0.2100 / x0.6 +0.0050 SOL (PAPER)",
		"paper by row at 0.050 SOL (fills/windows, x1.0 / x0.8 / x0.6): 5 1/2 +0.0020/+0.0010/+0.0000; 10 1/2 +0.0040/+0.0020/-0.0010; next 0/1 +0.0000/+0.0000/+0.0000",
		"budgets: fills 0/400", "fees today 0.0000/0.8000", "fees 0.0000/2.5000 SOL",
		"keys: size 0.050 k 12 tau 0.03582 min_dev 1 windows 2 after_sell 2 window 60 drop 0.075 exit 1 max_age 600s",
		`skips {"below_tau": 2949, "dev_buy": 11868, "mayhem": 21913}`, `gates {"max_windows": 3}`,
		`"pf1_k" REFUSED ("pf1_k": 100 (an integer 1..64))`, "PF1 PAYER TABLE loaded: /root/dip/pf1_payers.json",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if !strings.Contains(SnapshotText(v, ctx, 200), "dip52     PF1 (dip63: payer first-dump arm") {
		t.Errorf("snapshot lacks the PF1 block")
	}
	// live -> the day's fee budget reached -> back to log (held), the table stale
	feedStrs(M,
		`  PRESEND LIVE LEDGER MODES dip63: pf1 "paper" -> "live" (/root/dip/ledger_control_r124.json) | PF1 LIVE: every arm opens a REAL window`,
		`  PF1 BUDGET REACHED (fee_cap_day: failed-try / setup fees today (UTC) 0.800100 SOL >= 0.800000): PF1 goes back to LOG by itself; open PF1 positions finish their exit. To continue: raise that budget's key, write "pf1": "log", then "live"`,
		`  PRESEND LIVE LEDGER MODES dip63: pf1 "live" -> "log" (budget fee_cap_day)`,
		d63PF1Live)
	M.FeedJSONL([][]byte{[]byte(`{"ev":"pf1_budget","kind":"pf1","budget":"fee_cap_day","what":"failed-try / setup fees today (UTC) 0.800100 SOL >= 0.800000","mode":"live","fills":12,"realized":12300000,"fee_day":800100000,"fee_total":940000000,"limits":{"pf1_max_fills":400,"pf1_loss_cap":0.25,"pf1_fee_cap_day":0.8,"pf1_fee_cap":2.5},"t":1795012360000000000}`)})
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	v, _ = d52View(M)
	sec = d52Sec(v.D52, "pf1")
	txt = strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"mode LOG (live HELD", "tau 0.03000 (key)", "age 905 s (last_slot 477250000) STALE", "windows open 1 (paper 2)", "tries 4,320 (dry 0)", "fills 12 (late 0)",
		"median 9", "<=10 55%", "<=30 82%", "next slot 2", "fills with no sell 1", "real P&L +0.0123 SOL (11 results)",
		"fees today 0.8001/0.8000", "fees 0.9400/2.5000 SOL", "BUDGET REACHED: fee_cap_day", "not sent pf1_position_open 40, rate_global 2",
		"PF1 BUDGET REACHED (fee_cap_day: failed-try / setup fees today (UTC) 0.800100 SOL >= 0.800000)",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("live lacks %q:\n%s", w, txt)
		}
	}
	p := M.D52.d63.pf
	if p.trips != 1 || p.latch != "fee_cap_day" || p.fills != 12 || p.real != 12300000 || p.feeDay != 800100000 || p.fee != 940000000 || p.bFillsMax != 400 {
		t.Errorf("pf1 %+v", p)
	}
	bi := -1
	for i, l := range sec.Lines {
		if strings.HasPrefix(l, "budgets: ") {
			bi = i
		}
	}
	if sec.Tones[0] != "warn" || bi < 0 || sec.Tones[bi] != "warn" {
		t.Errorf("tones (held / stale table on the head line, the budget line): %v", sec.Tones)
	}
	js := strings.Join(strings.Fields(SnapshotJSON(v, ctx, nil)), "") // whitespace out (the dump is indented)
	for _, w := range []string{`"pf1":{"mode":"log"`, `"latch":"fee_cap_day"`, `"budget_fees_today":[800100000,800000000]`, `"tx_behind_p50":"9"`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %q", w)
		}
	}
}

// a dip62s run (no dip63 line or record): no SEND PROFILES / PF1 block, the PD7 line, the snapshot and the JSON as before
func TestD63Absent(t *testing.T) {
	// + a dip62q HM1 fill: its own "tx_behind" inside the "hm1" part (r123's records), and its realized: not dip63's
	recs := append(append([]string{}, d62lRecs[:len(d62lRecs)-1]...),
		`{"ev":"presend_live_fill","hm1":{"read_class":"whole","sale":[477466825,263],"sale_seen":true,"size":400000000,"tx_behind":262},"idx":525,"kind":"hm1","mint":"MintH","sol_in":400000000,"spend":400000000,"t":1795012360000000000,"w":77}`,
		`{"ev":"presend_live_realized","kind":"hm1","mint":"MintH","pnl":-20000000,"w":77}`, d62lRecs[len(d62lRecs)-1])
	M := d63Model(t, append(append([]string{}, r36Start...), r36Status, d62sStatusProbe), recs)
	v, ctx := d52View(M)
	if M.D52.d63 != nil {
		t.Fatalf("dip63 state without its lines: %+v", M.D52.d63)
	}
	if d52Sec(v.D52, "send63") != nil || d52Sec(v.D52, "pf1") != nil {
		t.Fatal("a dip63 block without its records")
	}
	pd := strings.Join(d52Sec(v.D52, "d62l").Lines, "\n")
	if strings.Contains(pd, "exits") || strings.Contains(pd, "dip63") {
		t.Fatalf("PD7 exit keys without them:\n%s", pd)
	}
	snap, js := SnapshotText(v, ctx, 200), SnapshotJSON(v, ctx, nil)
	for _, w := range []string{"SEND PROFILES", "PF1", "dip63", "send63", "pd7v_exit_slots"} {
		if strings.Contains(snap, w) || strings.Contains(js, w) {
			t.Errorf("%q in the snapshot / JSON of a dip62s run", w)
		}
	}
	// the dip62s-only model renders the same text whether or not dip63's code looked at its lines (a second model fed the same)
	M2 := d63Model(t, append(append([]string{}, r36Start...), r36Status, d62sStatusProbe), recs)
	v2, ctx2 := d52View(M2)
	if SnapshotText(v2, ctx2, 200) != snap {
		t.Error("not deterministic")
	}
}
