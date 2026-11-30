package core

import (
	"strings"
	"testing"
)

// dip62i..l: synthetic records in the engine's own formats (ps62i/j/k/l.rs, dip62i..l_tests.rs): a PD7V6 live window with a
// fill on a toolmarked token (own BY KIND row, counted in RUN P&L), its paper records, the rival gate, the value list, the
// toolmark marks / would-skips, a percent-mode breaker trip, dip62j/l hot keys, run_end parts.
const mV6 = "MintV6AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"

var d62lRecs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"presend_live_pd7v_list","ok":true,"n":42,"was":0,"path":"/x/v.json","list":{},"start":true,"t":1795012346100000000}`,
	`{"ev":"presend_live_pd7v6_start","cfg":{"size":200000000,"k":11},"mode":"log","t":1795012346200000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip62k":{"pd7v6":"live"},"was":{"dip62k":{"pd7v6":"log"}},"path":"/x/ctl.json","t":1795012347000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip62l":{"toolmark":"live"},"was":{"dip62l":{"toolmark":"log"}},"path":"/x/ctl.json","t":1795012347100000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip62j":{"breaker_spec":"2:14%:30:45"},"was":{"dip62j":{"breaker_spec":"2:0.1:30:60"}},"path":"/x/ctl.json","t":1795012347200000000}`,
	`{"ev":"presend_live_pd7v6_arm","mode":"live","mint":"` + mV6 + `","holder":"H1","slot":10,"k":11,"size":200000000,"w":7,"variant":"pd7v6","t":1795012350000000000}`,
	`{"ev":"presend_attempt","dry":false,"kind":"pd7v6","path":"lane-a","sig":"V1","t":1795012350100000000,"w":7}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"6042","sig":"V1","t":1795012350200000000,"t_send":1795012350100000000,"w":7}`,
	`{"ev":"presend_attempt","dry":false,"kind":"pd7v6","path":"lane-b","sig":"V2","t":1795012350300000000,"w":7}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":0,"path":"lane-b","res":"ok","sig":"V2","t":1795012350400000000,"t_send":1795012350300000000,"w":7}`,
	`{"ev":"presend_live_fill","w":7,"mint":"` + mV6 + `","kind":"pd7v6","toolmark":{"tool":"W100k","n":3,"mode":"log"},"path":"lane-b","sol_in":200000000,"spend":200000000,"t":1795012350400000000}`,
	`{"ev":"presend_live_disarm","w":7,"mint":"` + mV6 + `","kind":"pd7v6","why":"filled","t":1795012350500000000}`,
	`{"ev":"presend_live_close","w":7,"mint":"` + mV6 + `","kind":"pd7v6","result":"sold","exit_why":"time-limit"}`,
	`{"ev":"presend_live_realized","w":7,"mint":"` + mV6 + `","kind":"pd7v6","pnl":-40000000}`,
	`{"ev":"presend_live_pd7v6_result","mode":"live","mint":"` + mV6 + `","holder":"H1","result":"dump","variant":"pd7v6","armed_slots":2,"tries":2,"try_fee":5000,"size":200000000,"w":7,"fills":{"10|0.2":{"fill":true,"pnl":[0.01,0.0,-0.01]}},"t":1795012351000000000}`,
	`{"ev":"presend_live_pd7_rival","w":3,"mint":"MintR","kind":"predl7","mode":"log","max":2,"tries":5,"passed":2,"withheld":0,"would":3,"open":0,"rivals_min":3,"rivals_max":4,"t":1795012352000000000}`,
	`{"ev":"presend_live_toolmark","mint":"MintTM","tool":"P755","n":2,"slot":30,"age":4,"mode":"live","armed":9,"t":1795012353000000000}`,
	`{"ev":"presend_live_toolmark_would","mint":"MintTM2","kind":"rearm","tool":"W100k","n":5,"slot":31,"t":1795012353100000000}`,
	`{"ev":"presend_live_breaker","losses":2,"last_mint":"MintB","last_pnl":-30000000,"pause_min":45,"trips":1,"spec":"2:14%:30:45","mode":"live","last_pct":-15.2}`,
	`{"ev":"run_end","presend_live":{"dip62l":{"toolmark":"live","marked":{"w100k":1,"p755":1},"windows_ended":1,"fills_on_marked":1},"dip62i":{"pd7_rival":"log","arms":1}}}`,
}

func TestD62LRecords(t *testing.T) {
	M := d52Model(t, d62lRecs)
	v, _ := d52View(M)
	const v6Net = -40000000 - 5000
	if v.Total != v6Net || v.PS.Net != v.Total {
		t.Fatalf("total %d (pre-send %d), want %d", v.Total, v.PS.Net, int64(v6Net))
	}
	rows, _ := v.KindRows()
	var got *ArmKindAgg
	for i := range rows {
		if rows[i].Kind == "pd7v6" {
			got = &rows[i]
		}
	}
	if got == nil || got.Name != "PD7V6" || got.Fills != 1 || got.Real != -40000000 || got.Fees != 5000 || got.Net != v6Net {
		t.Fatalf("pd7v6 row %+v (rows %+v)", got, rows)
	}
	if M.D52.paper["pd7v6"] == nil {
		t.Fatalf("no pd7v6 paper: %v", M.D52.paperOrd)
	}
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d62l")
	if sec == nil {
		t.Fatalf("no d62l section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{"PD7 RIVAL GATE (pd7_rival LOG)", "log: 1 windows, tries 5 (passed 2, WITHHELD 0, would withhold 3, open 0)", "PD7 VALUE LIST: 42 wallets",
		"pd7v6 LIVE", "TOOLMARK LIVE", "P755 1", "would skip (log) by kind: RA 1", "fills on marked tokens: PD7V6 1, realized -0.0400 over 1",
		"engine's run_end dip62i:", "engine's run_end dip62l:", "windows_ended 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{"toolmark", "breaker_spec", "2:14%:30:45"} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	tr := M.V5.tr.trips
	if len(tr) != 1 || tr[0].LossThr != "14%" || tr[0].WinMin != "30" || !tr[0].HasPct || tr[0].LastPct != -15.2 || tr[0].Log {
		t.Fatalf("breaker trip %+v", tr)
	}
}

func TestDipKeyLetter(t *testing.T) {
	for k, want := range map[string]int{"dip52": 52, "dip62f": 62, "dip62l": 62} {
		if n, ok := dipKeyRe(k); !ok || n != want {
			t.Errorf("%s -> %d %v", k, n, ok)
		}
	}
	for _, k := range []string{"dip", "dipx", "dip62ff", "dipA"} {
		if _, ok := dipKeyRe(k); ok {
			t.Errorf("%s accepted", k)
		}
	}
}
