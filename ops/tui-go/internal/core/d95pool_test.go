package core

import (
	"os"
	"strings"
	"testing"
)

// dip95 THE POOL ARM (dipmon-go-95): the engine's pp1_* records (ps95_pp1.rs) in the block of their own; a refused list, a dead stream and
// drops are warnings; run_end is the last word; no record of the arm = no block, and its records never become T2 / RE-ARM numbers.
func TestD95Pool(t *testing.T) {
	st := func(listed, drop, listOK, silent string) string {
		return `{"ev":"pp1_status","mode":"log","name":"POOL","pools":12,"launches":900,"slots":280,"tx":61000,"trades":9000,"tries":52000,"tries_failed":41000,"listed":` + listed + `,"cands":340,"on":41,"windows":9,"open":1,` +
			`"ends":{"off":8},"not_used":{"gap":5},"chain_breaks":2,"unlaunched":3,"small":1,"second":0,"bad_events":0,"late":{"tx":7,"trades":1,"listed":2,"after_decision_slot":0,"forced_slots":4},` +
			`"list":{"ok":` + listOK + `,"run":"20261223_0350","wallets":1276,"age_h":7.5,"err":null},"model":{"ok":true,"sha":"63ae3cf57e76","err":null},` +
			`"feed":{"rx":61000,"drop":` + drop + `,"conns":1,"errs":0,"last_err":"","silent":` + silent + `,"silences":0,"tap_drop":0,"slot":485000300,"closed":485000299,"clock":485000300,"buffered":3},` +
			`"ms":{"after_slot_end":[-91.2,38.5],"provider_lag":[12.1,40.2],"before_decided_slot":[131.4,152.9]},"speed_us":{"tx":[0.1,0.4],"slot":[86.4,351.5]},"paper_msgs":8000,"t":1798100060000000000}`
	}
	recs := []string{
		`{"ev":"run_start","t":1798100000000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip95":{"pp1":"log","pp1_size":0.49},"was":{"dip95":{"pp1":"off","pp1_size":0.49}},"path":"/root/dip/ledger_control_r147.json","t":1798100000100000000}`,
		`{"ev":"pp1_feed","ok":true,"what":"started","feed":"x","include":"PumpSwap","failed":true,"t":1798100000100000000}`,
		`{"ev":"pp1_file","what":"model","ok":true,"path":"/root/dip/pp1_model.json","name":"P32","t":1798100000200000000}`,
		`{"ev":"pp1_pool","name":"POOL","mint":"MintP1","pool":"PoolP1","slot":485000100,"idx":3,"quote0":85.0,"curve_trades":900,"t":1798100010000000000}`,
		`{"ev":"pp1_arm","name":"POOL","mode":"log","mint":"MintP1","pool":"PoolP1","cw":1,"lo":485000200,"part":0,"score":0.0004,"sum5":0.0018,"price":0.0004,"vsol":102.5,"fee_bps":125,"age":100,"clock":485000199,"t":1798100011000000000}`,
		`{"ev":"pp1_window_end","name":"POOL","mode":"log","mint":"MintP1","pool":"PoolP1","cw":1,"w":null,"why":"off","lo":485000200,"hi":485000205,"part":0,"score":0.0004,"best":0.0005,"sum5":0.0018,"k":10,"size":490000000,"drop":0.12,"exit":5,"fee_bps":125,"t":1798100012000000000}`,
		st("1400", "0", "true", "false"),
		`{"ev":"paper_status","arms":[{"kind":"pp1","name":"POOL","mode":"log","windows":9,"would_fills":3.2,"fills":0,"paper_fills":0.0,"paper_sol":0.0125,"sigma_sol":0.02}],"model":"v2","t":1798100065000000000}`,
	}
	txt, sec, R, _ := d90Text(t, recs, "d95pool")
	t.Log("\n" + strings.Join(sec.Lines, "\n"))
	for _, w := range []string{"LOG", "list ok (1,276 wallets, 7.5 h old)", "model ok", "pools 12", "listed tries 1,400 of 52,000", "ON slots 41 in 9 windows (open 1)", "ON slots not used: gap 5", "windows ended (whole file): 1, 6 slots: off 1",
		"stream: 61,000 txs, dropped 0", "decided 131 / 153 before its slot", "late: listed tries 2, trades 1, slots closed by the clock 4", "per slot 86 / 352", "common paper: +0.0125", "a landing on pools was never measured", "the last pp1_status of 1 status records"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("warnings on a healthy arm: %v", sec.Tones)
	}
	if v, ok := sec.JSON.Get("windows_ended"); !ok || v != int64(1) {
		t.Errorf("json windows_ended %v", v)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, "pp1") {
		t.Errorf("CONTROL STATE without the arm's mode:\n%s", ctl)
	}
	for _, k := range []string{"d90bn1", "d92rec1", "d91rec"} {
		if d52Sec(R, k) != nil {
			t.Errorf("another part's block (%s) without a record of it", k)
		}
	}
	// what must be seen at once
	txt, sec, _, _ = d90Text(t, append(append([]string{}, recs...), st("1400", "55", "false", "true"), `{"ev":"pp1_file","what":"list","ok":false,"err":"no such file","t":1}`, `{"ev":"pp1_feed","ok":false,"what":"silent","ms":2100,"slot":485000400,"t":1}`), "d95pool")
	for _, w := range []string{"its LIST WAS REFUSED: no such file", "its stream: SILENT at slot 485,000,400", "list NOT USABLE", "NO DECISIONS", "dropped 55"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 4 {
		t.Errorf("tones %v", sec.Tones)
	}
	txt, _, _, _ = d90Text(t, append(append([]string{}, recs...), `{"ev":"pp1_feed","ok":false,"what":"core thread died","t":1}`), "d95pool")
	if !strings.Contains(txt, "its stream: core thread died") {
		t.Errorf("a dead thread is not said:\n%s", txt)
	}
	// run_end is the last word
	end := strings.Replace(strings.Replace(st("1777", "0", "true", "false"), `"ev":"pp1_status",`, "", 1), `,"t":1798100060000000000}`, "}", 1)
	txt, _, _, _ = d90Text(t, append(append([]string{}, recs...), `{"ev":"run_end","presend_live":{"dip95_pool":`+end+`},"t":1798100070000000000}`), "d95pool")
	if !strings.Contains(txt, "listed tries 1,777") || !strings.Contains(txt, "source: run_end") {
		t.Errorf("run_end:\n%s", txt)
	}
	// no record of the arm: no section
	M := d52Model(t, recs[:1])
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d95pool") != nil {
		t.Error("a section without a record")
	}
}

// STAGE 2: the records are the engine's own (dip95_live_buy_and_timer_sale with DIP95_DUMP): 10 tries, one fill, the timer's sale. The arm's
// result is in the RUN P&L exactly once; a cap, unsold tokens and tokens that are not the arm's are said.
func TestD95PoolLive(t *testing.T) {
	raw, err := os.ReadFile("testdata/d95live.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	recs := append([]string{`{"ev":"run_start","t":1798100000000000000}`}, strings.Split(strings.TrimSpace(string(raw)), "\n")...)
	const net = int64(-12241691) // the engine's own "realized" in the last record
	txt, sec, _, v := d90Text(t, recs, "d95pool")
	t.Log("\n" + sec.Title + "\n" + strings.Join(sec.Lines, "\n"))
	if v.Total != net || !strings.Contains(recs[len(recs)-1], `"realized":-12241691`) {
		t.Errorf("RUN P&L %d, the engine's result %d", v.Total, net)
	}
	if r := d90Row(v, "pp1"); r == nil || r.Net != net || r.Fills != 1 {
		t.Errorf("the arm's row: %+v", r)
	}
	for _, w := range []string{"LIVE: 10 tries, 1 fills (0 won, 0 open), net -0.0122 SOL", "timer, held 5 slots, net -0.0122 SOL", "tries not sent: holding 10"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if !strings.Contains(sec.Title, "in the run total") || len(sec.Tones) != 1 { // (no list / model in this file: NO DECISIONS)
		t.Errorf("title %q tones %v", sec.Title, sec.Tones)
	}
	txt, _, _, v = d90Text(t, append(append([]string{}, recs...),
		`{"ev":"pp1_budget","why":"loss_cap","fills":1,"t":1798100002000000000}`,
		`{"ev":"pp1_position","n":2,"mint":"MintZ","pool":"PoolZ","exit":"UNSOLD","tokens":777,"sol_in":490000000,"sol_out":0,"costs":9500,"net":-490009500,"run_net":-502251191,"t":1798100003000000000}`,
		`{"ev":"pp1_exit","what":"not_ours","mint":"MintQ","tokens":5,"other_arm":true,"t":1798100003000000000}`), "d95pool")
	for _, w := range []string{"CAP REACHED (loss_cap)", "SELL BY HAND: MintZ (777 tokens)", "MintQ (5 tokens, not the arm's)"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if v.Total != -502251191 {
		t.Errorf("RUN P&L with an unsold position: %d", v.Total)
	}
}
