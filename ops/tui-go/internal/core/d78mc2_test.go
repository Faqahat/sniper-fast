package core

import (
	"strings"
	"testing"
)

// dip78 MC2: synthetic records in the engine's own formats (ps78_mc2.rs): the keys (one nested object), LOG windows (a would-fill the source
// bought first in, a would-fill we were first in, a tail close, an overlap), a status; PROBE: probes sent / landed / unseen with the
// trades ahead after the crossing; LIVE: two tries, a fill, its realized result, a budget, run_end.dip78_mc2.
const mc2Keys = `"mc2_sources":[["E5Tpm4adrxA6bYdNPyrSU8FLKrCa4QGaCbjSniNHVMrq","F2USdvPt8T4yexQpHUp5CDr4EQe359z2bN1oos3yLYFN",6]],"mc2_any_signer_on_program":true,"mc2_types":[5,6,7,8],` +
	`"mc2_vsol":[31.5,90.0],"mc2_min_age":8,"mc2_max_age":3000,"mc2_same_slot_idx":150,"mc2_tail":2,"mc2_cooldown":2,"mc2_arm_max":4,"mc2_gate":"t07","mc2_size":0.25,"mc2_exit":1,` +
	`"mc2_tries_jito":24,"mc2_tries_batched":8,"mc2_tail_rate":0.5,"mc2_tail_from":6,"mc2_max_tps":30,"mc2_cu_limit":95000,"mc2_max_open":2,"mc2_max_fills":150,"mc2_loss_cap":0.15,` +
	`"mc2_fee_cap":0.1,"mc2_probe_rate":0.1,"mc2_probe_fee_cap":0.3,"mc2_slot_txs":1080,"mc2_filters_live":[]`

var d78mc2Recs = []string{
	`{"ev":"run_start","t":1797100000000000000}`,
	`{"dip78":{"mc2":{"mc2":"log",` + mc2Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797100000100000000,"was":{"dip78":{"mc2":{"mc2":"off",` + mc2Keys + `}}}}`,
	`{"ev":"mc2_window","w":1,"mint":"M1","mode":"log","start":"same_slot","first":{"slot":100,"idx":7,"typ":7},"tries":3,"lo":100,"hi":103,"close":"would_fill","k":8,"size":250000000,` +
		`"wf":{"slot":103,"idx":300,"drop_pct":6.8,"next":{"n":2,"ret_first":0.05,"ret_last":0.04}},"rival_buy":[103,312],"rival_first":true,"block":[],"overlap":null,"not_armed":null,"probe":null,"live":null,"t":1797100001000000000}`,
	`{"ev":"mc2_window","w":2,"mint":"M2","mode":"log","start":"next_slot","first":{"slot":200,"idx":200,"typ":8},"tries":1,"lo":201,"hi":202,"close":"would_fill","k":8,"size":250000000,` +
		`"wf":{"slot":201,"idx":40,"drop_pct":5.0,"next":{"n":1,"ret_first":0.0,"ret_last":0.02}},"rival_buy":[202,5],"rival_first":false,"block":[],"overlap":null,"not_armed":null,"probe":null,"live":null,"t":1797100002000000000}`,
	`{"ev":"mc2_window","w":3,"mint":"M3","mode":"log","start":"same_slot","first":{"slot":300,"idx":9,"typ":5},"tries":1,"lo":300,"hi":302,"close":"tail","k":8,"size":250000000,"wf":null,` +
		`"rival_buy":null,"rival_first":null,"block":[],"overlap":"t2","not_armed":null,"probe":null,"live":null,"t":1797100003000000000}`,
	`{"counts":{"tries":40,"any_signer":2,"late":1,"not_followed":5,"young":3,"old":1,"vsol_out":2,"cooldown":4,"open":1,"r1_windows":1,"rate_capped":{},"probe":{"windows":0},"live":{"windows":0}},` +
		`"ev":"mc2_status","held":false,"budget":null,"keys":{` + mc2Keys + `},"mode":"log","name":"MC2","hist":["10:00:00Z mc2 \"off\" -> \"log\""],"t":1797100004000000000}`,
	// probe
	`{"dip78":{"mc2":{"mc2":"probe",` + mc2Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797100005000000000,"was":{"dip78":{"mc2":{"mc2":"log",` + mc2Keys + `}}}}`,
	`{"ev":"mc2_probe_send","kind":"mc2","w":2199023255553,"min_out":18446744073709551615,"would_min_out":5,"slot":400,"t":1797100005100000000}`,
	`{"ev":"mc2_probe_send","kind":"mc2","w":2199023255553,"min_out":18446744073709551615,"would_min_out":5,"slot":401,"t":1797100005200000000}`,
	`{"ev":"mc2_probe_send","kind":"mc2","w":2199023255553,"min_out":18446744073709551615,"would_min_out":5,"slot":401,"t":1797100005300000000}`,
	`{"ev":"mc2_probe","w":4,"pw":2199023255553,"res":"6042","fee":200000,"slot":401,"idx":110,"cross":[401,100],"ahead":1,"next_slot":false,"first":"us","gate":{"pass":true},"would_fill":true,"t":1797100005400000000}`,
	`{"ev":"mc2_probe","w":4,"pw":2199023255553,"res":"6042","fee":200000,"slot":402,"idx":3,"cross":[401,100],"ahead":7,"next_slot":true,"first":"source","gate":{"pass":false},"would_fill":false,"t":1797100005500000000}`,
	`{"ev":"mc2_probe","w":4,"pw":2199023255553,"res":"unseen","fee":0,"t":1797100005600000000}`,
	`{"ev":"mc2_overlap","w":5,"mint":"M5","other":"t2","side":"probe_superseded","why":"superseded","t":1797100005700000000}`,
	// live
	`{"dip78":{"mc2":{"mc2":"live",` + mc2Keys + `}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797100006000000000,"was":{"dip78":{"mc2":{"mc2":"probe",` + mc2Keys + `}}}}`,
	`{"ev":"presend_attempt","kind":"mc2","w":801,"mint":"M6","sig":"L1","slot":500,"min_out":12,"mc2":{"probe":false},"t":1797100006100000000}`,
	`{"ev":"presend_attempt","kind":"mc2","w":801,"mint":"M6","sig":"L2","slot":500,"min_out":12,"mc2":{"probe":false},"t":1797100006200000000}`,
	`{"ev":"mc2_fill","w":6,"lw":801,"mint":"M6","sig":"L1","tokens":100,"sol_in":250000000,"mc2":{"slot":500},"t":1797100006300000000}`,
	`{"ev":"presend_live_fill","kind":"mc2","w":801,"mint":"M6","sol_in":250000000,"spend":250000000,"t":1797100006310000000}`,
	`{"ev":"mc2_live_end","w":6,"lw":801,"mint":"M6","why":"fill","t":1797100006320000000}`,
	`{"ev":"presend_live_realized","kind":"mc2","w":801,"mint":"M6","pnl":30000000,"t":1797100007000000000}`,
	`{"ev":"mc2_realized","pnl":30000000,"realized":30000000,"n":1,"wins":1,"t":1797100007100000000}`,
	`{"ev":"mc2_budget","budget":"mc2_max_fills","what":"1 fills >= 1","mode":"live","t":1797100007200000000}`,
	`{"counts":{"tries":50,"open":0,"rate_capped":{"mc2_tps":12,"mc2_reserve_lane":3},"probe":{"windows":1},"live":{"windows":1,"fee_failed":10000,"fee_24h":10000}},` +
		`"ev":"mc2_status","held":true,"budget":"mc2_max_fills","keys":{` + mc2Keys + `},"mode":"log","name":"MC2","hist":["10:00:00Z a","10:05:00Z mc2 \"live\" -> \"log\" (budget mc2_max_fills)"],"t":1797100008000000000}`,
	`{"ev":"run_end","presend_live":{"dip78_mc2":{"name":"MC2","mode":"log","held":true,"budget":"mc2_max_fills","trips":1,"counts":{"tries":50}}}}`,
}

func TestD78MC2Records(t *testing.T) {
	M := d52Model(t, d78mc2Recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d78mc2")
	if sec == nil {
		t.Fatalf("no d78mc2 section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"MC2 LOG BUDGET mc2_max_fills (1 fills >= 1): back to LOG · source tries 50",
		"LOG: windows 3, same-slot start 2", "closes tail 1 would_fill 2",
		"would-fills 2 (one slot later at 0.25 SOL: mean +3.00%)",
		"the source first in 1 of 2 (50%; us first 1)",
		"overlap probe_superseded:t2 1 t2 1",
		"PROBE: windows 1, probes sent 3, landed 2, unseen 1 · trades ahead of us after the crossing p25 / p50 / p75 1 / 7 / 7 (n 2), next slot 50%, before the crossing 0",
		"first us 1 / source 1 · would-fill at our landing 1 · probe fees 0.0004 / 0.3 SOL",
		"LIVE: windows 1, tries 2, fills 1, wins 1 · REALIZED +0.0300 (1) · try bill 0.0000 SOL · NET +0.0300 · ends fill 1",
		"budgets: fills 1 / 150 · failed-try fees (24 h) 0.0000 / 0.1 SOL · realized +0.0300 vs loss cap 0.15 SOL · size 0.25 SOL, exit 1 slot(s), <= 2 open",
		"sending: 24 / 8 tries per slot (Jito-Agave / batched leaders), x0.5 from window slot 6, <= 30 / s, CU limit 95000 · refused by the rate caps mc2_reserve_lane 3, mc2_tps 12",
		"changes: 10:00:00Z a | 10:05:00Z mc2 \"live\" -> \"log\" (budget mc2_max_fills)",
		"engine's run_end dip78_mc2: mode log, budget mc2_max_fills, trips 1",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if sec.Tones[0] != "warn" {
		t.Errorf("the budget line is a warning")
	}
	J := sec.JSON
	g := func(k string) any { v, _ := J.Get(k); return v }
	if g("windows") != int64(3) || g("probe_sent") != int64(3) || g("fills") != int64(1) || g("mode") != "log" {
		t.Errorf("json: %v %v %v %v", g("windows"), g("probe_sent"), g("fills"), g("mode"))
	}
	// the control keys: the mode in D.ctl (one nested object)
	if c, ok := M.D52.ctl["mc2"]; !ok || c.Val != "live" || c.Src != "dip78" {
		t.Errorf("ctl mc2: %+v", c)
	}
	// MC2's live fills are its own lane in the older tables, never T2's
	if laneKind("mc2") != "MC2" || laneKind("mc1") != "T2" || KindName("mc2") != "MC2" {
		t.Errorf("laneKind / KindName")
	}
}

func TestD78MC2Absent(t *testing.T) {
	M := d52Model(t, d52Recs)
	v, _ := d52View(M)
	if R := M.D52.Report(v, M); d52Sec(R, "d78mc2") != nil || M.D52.d78mc2 != nil {
		t.Fatal("an MC2 block on a run without MC2")
	}
}

// dip78 "blocklist_rearm": "log": a re-arm arm carrying bl_would (the check's blocklist hit that would have skipped it) -> the FILTERS LOG row
// "RA blocklist (log)" scored on its real fill; the filter state's key -> the CONTROL STATE line "RA blocklist (live|log)"
func TestD78BlocklistRearm(t *testing.T) {
	recs := []string{
		`{"ev":"run_start","t":1797100000000000000}`,
		`{"changed":{},"ev":"presend_live_filter_state","fh":"abc","fv":2,"src":"control","state":{"blocklist_rearm":"log","whale":"live"},"t":1797100000100000000}`,
		`{"bl_would":{"pct":7.5,"role":"dumper","wallet":"WaLLetBL78xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx","why":"dumper r130"},"check_slot":1003,"dump":{"mint":"MintB78","sig":"DB78","slot":1000,"t":1797100001000000000},` +
			`"en_slot":1023,"ev":"presend_live_arm","kind":"rearm","mint":"MintB78","spend":550000000,"t":1797100001100000000,"w":21}`,
		`{"ev":"presend_live_fill","kind":"rearm","mint":"MintB78","sig":"FB78","slot":1004,"sol_in":550000000,"spend":550000000,"t":1797100001200000000,"tokens":1000,"w":21}`,
		`{"ev":"presend_live_realized","kind":"rearm","mint":"MintB78","pnl":-40000000,"t":1797100002000000000,"w":21}`,
	}
	M := d52Model(t, recs)
	R := M.Filt.Report("", nil)
	row, ok := R.Row("bl_rearm")
	if !ok || row.Type != "LOG" || row.Name != "RA blocklist (log)" || row.Blocked != 1 || row.LoseN != 1 {
		t.Fatalf("the RA blocklist log row: %+v (ok %v)", row, ok)
	}
	v, _ := d52View(M)
	sec := d52Sec(M.D52.Report(v, M), "control")
	if sec == nil || !strings.Contains(strings.Join(sec.Lines, "\n"), "RA blocklist (live|log) (key \"blocklist_rearm\"): LOG") {
		t.Fatalf("the control state line: %v", sec)
	}
	// absent: neither
	M2 := d52Model(t, recs[:1])
	if _, ok := M2.Filt.Report("", nil).Row("bl_rearm"); ok {
		t.Fatal("no bl_would: no row")
	}
}
