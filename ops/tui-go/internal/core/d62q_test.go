package core

import (
	"strings"
	"testing"
)

// dip62q: synthetic records in the engine's own formats (ps62q.rs, dip62q_*_tests.rs): the hot keys' state, HM1 live fills with
// their read class / "sale seen first" / fallback account, their realized results, the value tier per chain, the DX1 scorer's
// result part (a passing exit slot, a would-skip one, a real fill the scorer would block).
var d62qRecs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"presend_live_hm1_start","cfg":{"size":200000000,"k":4,"p":{"hm1_cut":0.0006,"hm1_version":"B"}},"mode":"log","t":1795012346100000000}`,
	`{"ev":"presend_live_devx_start","cfg":{"size":200000000,"k":8},"mode":"log","t":1795012346200000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip62q":{"hm1_missing":"pass","hm1_acct_fallback":"on","hm1_tier":"log","hm1_tier_spec":[[0.002,0.2],[0.004,0.35],[0.006,0.5]],"hm1_tier_max":0.5,"hm1_tier_ab":"off"},"was":{"dip62q":{"hm1_missing":"block","hm1_acct_fallback":"off","hm1_tier":"off","hm1_tier_spec":[[0.002,0.2],[0.004,0.35],[0.006,0.5]],"hm1_tier_max":0.5,"hm1_tier_ab":"off"}},"path":"/x/ctl.json","t":1795012347000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip62q":{"devx_score":"log","devx_score_model":"/x/dx1_model.json","devx_keep_on_t2":"on"},"was":{"dip62q":{"devx_score":"off","devx_score_model":null,"devx_keep_on_t2":"off"}},"path":"/x/ctl.json","t":1795012347100000000}`,
	`{"ev":"presend_live_ledger_mode","ok":false,"key":"hm1_tier","err":"held","kept":"log","path":"/x/ctl.json","dip62q":true,"t":1795012347200000000}`,
	`{"ev":"presend_live_fill","w":11,"mint":"MintH1","kind":"hm1","spend":200000000,"sol_in":200000000,"hm1":{"id":1,"read_class":"whole","acct_fb":false,"size":200000000,"sale_seen":true,"sale":[100,5],"tx_behind":30},"t":1795012350000000000}`,
	`{"ev":"presend_live_realized","w":11,"mint":"MintH1","kind":"hm1","pnl":12000000,"hm1":{"id":1,"read_class":"whole","acct_fb":false,"size":200000000,"sale_seen":true}}`,
	`{"ev":"presend_live_fill","w":12,"mint":"MintH2","kind":"hm1","spend":200000000,"sol_in":200000000,"hm1":{"id":2,"read_class":"missing","acct_fb":false,"size":200000000,"sale_seen":true,"sale":[200,5]},"t":1795012351000000000}`,
	`{"ev":"presend_live_realized","w":12,"mint":"MintH2","kind":"hm1","pnl":-8000000,"hm1":{"id":2,"read_class":"missing","acct_fb":false,"size":200000000,"sale_seen":true}}`,
	`{"ev":"presend_live_fill","w":13,"mint":"MintH3","kind":"hm1","spend":200000000,"sol_in":200000000,"hm1":{"id":3,"read_class":"missing","acct_fb":true,"size":200000000,"sale_seen":false,"sale":null},"t":1795012352000000000}`,
	`{"ev":"presend_live_hm1_result","mode":"live","mint":"MintH1","result":"sale","tries":8,"try_fee":10500,"w":11,"read":{"result":"whole","ms":40},"read_class":"whole","acct_fb":false,"tier":{"mode":"log","tier":2,"size":500000000,"skip":null},"fills":{"10|0.2":{"fill":true,"place":1,"pnl":[0.01,0.008,0.006]}},"dump":{"in_flight":"new"},"t":1795012353000000000}`,
	`{"ev":"presend_live_hm1_result","mode":"live","mint":"MintH2","result":"sale","tries":8,"try_fee":10500,"w":12,"read":{"result":"missing","ms":50},"read_class":"missing","acct_fb":false,"tier":{"mode":"log","tier":null,"size":0,"skip":"hm1_tier_v"},"fills":{"10|0.2":{"fill":false,"why":"limit"}},"dump":{"in_flight":"old"},"t":1795012354000000000}`,
	`{"ev":"presend_live_realized","w":21,"mint":"MintD1","kind":"devx","pnl":-11000000}`,
	`{"ev":"presend_live_devx_result","mode":"live","mint":"MintD1","result":"sale","tries":24,"try_fee":10500,"w":21,"fills":{"10|0.2":{"fill":true,"place":2,"pnl":[-0.004,-0.006,-0.008]}},"dump":{"closed":true},"score":{"mode":"log","model":"ab12cd34","theta":0.001,"slots":3,"pass":1,"fail":2,"na":0,"withheld":0,"saved_slots":2,"tries_saved":16,"exit":["fail",-0.0021],"prev":["fail",-0.003]},"t":1795012355000000000}`,
	`{"ev":"presend_live_devx_result","mode":"log","mint":"MintD2","result":"sale","tries":16,"try_fee":10500,"fills":{"10|0.2":{"fill":true,"place":1,"pnl":[0.02,0.015,0.01]}},"dump":{"closed":true},"score":{"mode":"log","model":"ab12cd34","theta":0.001,"slots":2,"pass":2,"fail":0,"na":0,"withheld":0,"saved_slots":0,"tries_saved":0,"exit":["pass",0.004],"prev":["pass",0.0035]},"t":1795012356000000000}`,
}

func TestD62QRecords(t *testing.T) {
	M := d52Model(t, d62qRecs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d62o")
	if sec == nil {
		t.Fatalf("no d62o section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, want := range []string{
		"dip62q keys: hm1_missing pass", "hm1_acct_fallback on", "hm1_tier log",
		"LIVE FILLS BY READ CLASS: whole 1 (sale seen first 1, fallback account 0, realized 1 ", "missing 2 (sale seen first 1, fallback account 1, realized 1 ",
		"value tier LOG (per chain): ", "tier 2 1", "skip (v) 1",
		"SCORER LOG (model ab12cd34)", "windows 2", "slots passed 3 / would skip 2 / not judged 0 (withheld 0)", "would-skip slots 2 = 16 tries saved",
		"by the exit slot's score: passing 1 fills +0.0200", "would skip 1 fills -0.0040", "REAL fills: kept 0 ", "would block 1 ",
		"devx_score log", "devx_keep_on_t2 on",
	} {
		if !strings.Contains(txt, want) {
			t.Fatalf("the block lacks %q:\n%s", want, txt)
		}
	}
	// the fill and realized records were only looked at: the HM1 fills are in the run's totals as before
	if v.Total != 12000000-8000000-11000000 {
		t.Fatalf("total %d", v.Total)
	}
}

// a run without a dip62q record: the block has none of the dip62q lines (dipmon-go-62p's screen)
func TestD62QAbsent(t *testing.T) {
	recs := []string{d62qRecs[0], d62qRecs[1], d62qRecs[2],
		`{"ev":"presend_live_hm1_result","mode":"log","mint":"MintH1","result":"sale","tries":8,"try_fee":10500,"read":{"result":"whole","ms":40},"fills":{"10|0.2":{"fill":true,"place":1,"pnl":[0.01,0.008,0.006]}},"dump":{"in_flight":"new"},"t":1795012353000000000}`,
		`{"ev":"presend_live_devx_result","mode":"log","mint":"MintD2","result":"sale","tries":16,"try_fee":10500,"fills":{"10|0.2":{"fill":true,"place":1,"pnl":[0.02,0.015,0.01]}},"dump":{"closed":true},"t":1795012356000000000}`}
	M := d52Model(t, recs)
	v, _ := d52View(M)
	sec := d52Sec(M.D52.Report(v, M), "d62o")
	if sec == nil {
		t.Fatalf("no d62o section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, no := range []string{"dip62q", "READ CLASS", "SCORER", "value tier", "devx_score", "devx_keep_on_t2"} {
		if strings.Contains(txt, no) {
			t.Fatalf("%q without a dip62q record:\n%s", no, txt)
		}
	}
}
