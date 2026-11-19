package core

import (
	"bytes"
	"math"
	"math/rand"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip53 MH1 (kind "mh1", log / paper only). testdata/dip53/sample_mh1_records.ndjson = the real hour record of the 3 h engine
// replay (sniper-predl7 engine_port/sample_mh1_records.jsonl) + every 28th crossed-window record and all cross_nofill ones
// (155 records); the expected sums come from an independent Python sum of the same lines.

func mh1Lines(t *testing.T, keep func(l []byte) bool) [][]byte {
	b, err := os.ReadFile(filepath.Join("testdata", "dip53", "sample_mh1_records.ndjson"))
	if err != nil {
		t.Fatal(err)
	}
	var out [][]byte
	for _, l := range bytes.Split(bytes.TrimSpace(b), []byte("\n")) {
		if keep == nil || keep(l) {
			out = append(out, l)
		}
	}
	return out
}

func mh1Model(t *testing.T, lines [][]byte, extra ...string) *Model {
	M := NewModel(0, 100)
	for _, x := range extra {
		lines = append(lines, []byte(x))
	}
	M.FeedJSONL(lines)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	return M
}

func nearE(a, b, eps float64) bool { return math.Abs(a-b) <= eps }

type mh1Want struct {
	fills     float64
	pnl, pnlC float64
}

func checkRows(t *testing.T, what string, s *mh1Sum, want map[int]mh1Want) {
	t.Helper()
	if len(s.rows) != len(want) {
		t.Fatalf("%s: rows %d", what, len(s.rows))
	}
	for r, w := range want {
		a := s.rows[r]
		if a == nil || a.Fills != w.fills || !nearE(a.Pnl, w.pnl, 1e-6) || !nearE(a.PnlC, w.pnlC, 1e-6) {
			t.Errorf("%s row %d: %+v, want %+v", what, r, a, w)
		}
	}
}

func TestD53Sample(t *testing.T) {
	M := mh1Model(t, mh1Lines(t, nil))
	v, ctx := d52View(M)
	m := M.D52.mh1
	if m == nil {
		t.Fatal("no MH1")
	}
	// the hour record (ALL windows)
	h := m.hour
	if h.n != 1 || h.windows != 60338 || h.armedSlots != 92924 || h.ends.Get("agent_traded") != 40229 || h.ends.Get("expired") != 15897 || h.ends.Get("cross") != 4207 ||
		h.ends.Get("cross_nofill") != 5 || h.tries != [2]float64{278772, 464620} || h.winSlots != 92807 || h.served != [2]float64{69226, 42088} || h.bSlots != 52888 ||
		!nearE(h.freeSum/h.bSlots, 20, 1e-9) || h.trades != 359558 || h.agent != 252149 || h.seenFirst != 0 {
		t.Fatalf("hour %+v", h)
	}
	for j, w := range [2][2]float64{{1.42452492, 2.3742082}, {2.927106, 4.87851}} {
		for i := range w {
			if !nearE(h.bill[j][i], w[i], 1e-6) {
				t.Errorf("bill[%d][%d] %v, want %v", j, i, h.bill[j][i], w[i])
			}
		}
	}
	checkRows(t, "hour", h, map[int]mh1Want{5: {4207, 9.667481, -29.451090}, 10: {4195, 9.745451, -29.248873}, 20: {4163, 9.019418, -29.378736},
		40: {4022, 7.463021, -28.331024}, 80: {3743, 4.803143, -25.924221}, -1: {3419, 1.035887, -24.264861}})
	// the crossed windows' own records (the subset in the testdata)
	c := m.cross
	if c.n != 155 || c.ends.Get("cross") != 150 || c.ends.Get("cross_nofill") != 5 || c.armedSlots != 226 || c.tries != [2]float64{678, 1130} ||
		!nearE(c.bill[0][0], 0.00346458, 1e-9) || !nearE(c.bill[1][1], 0.011865, 1e-9) || m.exits.Get("timer") != 449 || m.exits.Get("tp") != 381 {
		t.Fatalf("cross %+v exits %v", c, m.exits.Items())
	}
	subset := map[int]mh1Want{5: {150, 0.596753, -0.785027}, 10: {148, 0.595784, -0.766280}, 20: {145, 0.546394, -0.767963}, 40: {140, 0.572305, -0.679722},
		80: {128, 0.582078, -0.468685}, -1: {119, 0.569600, -0.331210}}
	checkRows(t, "cross", c, subset)
	if m.size != 0.057 || m.fee != [2]float64{5.11e-6, 1.05e-5} || m.perSlot != [2]float64{3, 5} || m.lastMode != "log" {
		t.Fatalf("cfg size %v fee %v perSlot %v mode %q", m.size, m.fee, m.perSlot, m.lastMode)
	}
	txt := SnapshotText(v, ctx, 110)
	for _, s := range []string{"RUN P&L   +0.0000 SOL", `dip52     MH1 PAPER (Mayhem pre-send, log records of kind "mh1": PAPER`, "mode LOG", "size 0.057 SOL", "tries 3 / 5 per armed slot",
		"a failed try 5,110 / 10,500 lamports", "windows 60,338: agent_traded 40,229", "qualifying-sell hit rate (crossed / windows) 7.0%", "armed slots 92,924 (1.54 per window)",
		"BOTH own-impact conventions side by side", "20       4,163               +9.0194          -29.3787", "end      3,419               +1.0359          -24.2649",
		"would-send tries: 278,772 at 3 per armed slot, 464,620 at 5", "at 5,110 lamports 1.4245 / 2.3742, at 10,500 lamports 2.9271 / 4.8785",
		"+8.321 | -30.673        +7.371 | -31.623        +6.818 | -32.176        +4.867 | -34.127",
		"could have served 74.6% of the armed window-slots at 3 tries per slot (69,226 of 92,807), 45.4% at 5 (42,088)", "free tries/s avg 20.0 over 52,888 slots",
		"seen BEFORE execution 0 of 4,212 crossed windows", "trades fed 359,558 (the agent's 252,149)", "dropped: in run_end only",
		"crossed windows with their own record 155: cross 150", `MH1 (key "mh1"): LOG`} {
		if !strings.Contains(txt, s) {
			t.Errorf("snapshot lacks %q", s)
		}
	}
	// PAPER: no run P&L, no pre-send, no generic paper kind, one RUN P&L line
	if v.Total != 0 || v.PS.Active || len(M.D52.paperOrd) != 0 || strings.Count(txt, "RUN P&L") != 1 || !v.D52.Any52 {
		t.Fatalf("MH1 paper leaked: total %d active %v paper kinds %v", v.Total, v.PS.Active, M.D52.paperOrd)
	}
	// every row line of the block carries BOTH conventions
	s := d52Sec(v.D52, "paper_mh1")
	rows, _ := s.JSON.Get("rows")
	for _, k := range rows.(*JObj).Keys {
		o, _ := rows.(*JObj).Get(k)
		if _, a := o.(*JObj).Get("pnl"); !a {
			t.Fatalf("row %s without pnl", k)
		}
		if _, b := o.(*JObj).Get("pnl_c"); !b {
			t.Fatalf("row %s without pnl_c", k)
		}
	}
	js := SnapshotJSON(v, ctx, nil)
	for _, x := range []string{`"paper_mh1"`, `"source": "hour_records"`, `"net_of_tries"`, `"served_share"`} {
		if !strings.Contains(js, x) {
			t.Errorf("JSON lacks %s", x)
		}
	}
}

// no hour record (a run cut inside its first hour): the cross records' own sums, said so; no hit rate
func TestD53Fallback(t *testing.T) {
	M := mh1Model(t, mh1Lines(t, func(l []byte) bool { return !bytes.Contains(l, []byte(`"presend_live_mh1_hour"`)) }))
	v, ctx := d52View(M)
	txt := SnapshotText(v, ctx, 110)
	for _, s := range []string{"NO hour record yet: the figures below are sums of the 155 CROSSED windows' own records only", "crossed windows 155: cross 150",
		"their armed slots 226", "5          150               +0.5968           -0.7850", "end        119               +0.5696           -0.3312",
		"would-send tries: 678 at 3 per armed slot, 1,130 at 5", "a failed try 5,110 / 10,500 lamports", "at 5,110 lamports 0.0035 / 0.0058, at 10,500 lamports 0.0071 / 0.0119", "paper exits of the filled rows: timer 449"} {
		if !strings.Contains(txt, s) {
			t.Errorf("fallback lacks %q", s)
		}
	}
	if strings.Contains(txt, "hit rate (crossed") || strings.Contains(txt, "could have served") {
		t.Errorf("the fallback claims a hit rate / a served share:\n%s", txt)
	}
}

// two hour records add up; the start record, the control key (dip53), a refusal, the filter state, run_end
func TestD53HoursControlEnd(t *testing.T) {
	hour := mh1Lines(t, func(l []byte) bool { return bytes.Contains(l, []byte(`"presend_live_mh1_hour"`)) })
	if len(hour) != 1 {
		t.Fatalf("hour records %d", len(hour))
	}
	h2 := bytes.Replace(hour[0], []byte(`"hour_pkt":"11-19 06"`), []byte(`"hour_pkt":"11-19 07"`), 1)
	M := mh1Model(t, [][]byte{hour[0], h2},
		`{"ev":"presend_live_mh1_start","kind":"mh1","cfg":{"preload":"/x/books.json","params":{"size":0.057,"tp":0.15,"timer":20,"limit":0.7,"tries":[3,5],"fail_fee":[5.11e-6,1.05e-5]},"tag":"v1"},"mode":"log","loaded":{"ok":true},"books":4000,"queue":16384,"global_cap":80,"t":1795050000000000000}`,
		`{"ev":"presend_live_filter_state","fv":0,"fh":"aaaa0000","src":"start","state":{"quiet":"live","predl7":"log","mh1":"log"},"changed":{},"t":1795050000100000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip53":{"mh1":"off"},"was":{"dip53":{"mh1":"log"}},"path":"/x/ctl.json","t":1795060000000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":false,"key":"mh1","err":"mh1 has no live mode","kept":"off","dip53":true,"t":1795060001000000000}`,
		`{"ev":"run_end","t":1795060002000000000,"presend_live":{"mh1":{"mode":"off","mayhem_tokens":4700,"fed":719116,"dropped":12,"agent_txs_seen_before_exec":3,"totals":{"windows":120676,"rows":[]}}}}`)
	v, ctx := d52View(M)
	h := M.D52.mh1.hour
	if h.n != 2 || h.windows != 120676 || h.ends.Get("cross") != 8414 || h.tries[1] != 929240 || !nearE(h.rows[20].Pnl, 2*9.019418, 2e-6) || !nearE(h.rows[20].PnlC, -2*29.378736, 2e-6) ||
		h.served[0] != 138452 || h.winSlots != 185614 {
		t.Fatalf("two hours %+v row20 %+v", h, h.rows[20])
	}
	txt := SnapshotText(v, ctx, 110)
	for _, s := range []string{"mode OFF", "exit tp 0.15, timer 20", "books 4,562", "global cap 80 tries/s", "windows 120,676", "2 hour record(s), newest 11-19 07 PKT",
		"20       8,326              +18.0388          -58.7575", "could have served 74.6%", "engine at the end: fed 719116, DROPPED 12, Mayhem tokens 4700", "windows 120,676",
		`MH1 (key "mh1"): OFF`, "log -> off", "REFUSED (mh1 has no live mode), stays off", "LOG (2): mh1 predl7"} {
		if !strings.Contains(txt, s) {
			t.Errorf("snapshot lacks %q", s)
		}
	}
	if v.Total != 0 {
		t.Fatalf("total %d", v.Total)
	}
}

// broken, cut, wrong-typed and unknown MH1 records never panic and never move the run P&L
func TestD53Garbage(t *testing.T) {
	M0 := d52Model(t, d52Recs)
	v0, _ := d52View(M0)
	real := mh1Lines(t, nil)
	extra := []string{`{"ev":"presend_live_mh1","kind":"mh1","end":7,"rows":"x","tries":{"a":1},"try_bill":[1,[2]],"seen":[1],"budget":"no","size":"big"}`,
		`{"ev":"presend_live_mh1","rows":[{"row":"x","fill":"yes","pnl":"a"},{"fill":true,"pnl":1e300,"pnl_c":null},7,null,{"row":5,"fill":true}]}`,
		`{"ev":"presend_live_mh1"}`, `{"ev":"presend_live_mh1_hour","windows":"many","ends":[1,2],"rows":[{"row":5}],"budget":{"served":"x","slots":-1},"lead_ms_avg":"soon","try_fee":7}`,
		`{"ev":"presend_live_mh1_hour"}`, `{"ev":"presend_live_mh1_start","cfg":"x","mode":7,"global_cap":"fast"}`, `{"ev":"presend_live_mh1_start","cfg":{"params":[1,2]}}`,
		`{"ev":"presend_live_mh1_day","windows":5}`, `{"ev":"presend_live_mh2","kind":"mh2","end":"cross","rows":[{"row":5,"fill":true,"pnl":9,"pnl_c":9}]}`,
		`{"ev":"run_end","mh1":{"totals":7,"fed":"x"},"presend_live":{"mh1":[1]}}`, `{"ev":"run_end","presend_live":{"mh1":{"fed":1}}}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip53":{"mh1":{"a":1}},"was":{"dip53":"x"}}`, string(real[1]), string(real[0])}
	r := rand.New(rand.NewSource(53))
	var lines [][]byte
	for _, x := range d52Recs {
		lines = append(lines, []byte(x))
	}
	for i := 0; i < 3000; i++ {
		b := []byte(extra[r.Intn(len(extra))])
		if r.Intn(3) == 0 && len(b) > 2 {
			b = b[:r.Intn(len(b))]
		}
		lines = append(lines, b)
	}
	M := NewModel(0, 100)
	M.FeedJSONL(lines)
	v, ctx := d52View(M)
	_ = SnapshotJSON(v, ctx, nil)
	txt := SnapshotText(v, ctx, 110)
	if v.Total != v0.Total || !strings.Contains(txt, "RUN P&L   +0.0740 SOL") || strings.Count(txt, "RUN P&L") != 1 {
		t.Fatalf("MH1 garbage moved the run P&L: %d vs %d", v.Total, v0.Total)
	}
	if !strings.Contains(txt, "MH1 PAPER") || len(v.Kinds) != len(v0.Kinds) {
		t.Fatalf("no MH1 block, or MH1 became a live kind: kinds %d vs %d", len(v.Kinds), len(v0.Kinds))
	}
}

// older runs: no MH1 anywhere
func TestD53Old(t *testing.T) {
	for _, M := range []*Model{v5Model(t), d52Model(t, d52Recs)} {
		v, ctx := d52View(M)
		if M.D52.mh1 != nil || strings.Contains(SnapshotText(v, ctx, 110), "MH1") || strings.Contains(SnapshotJSON(v, ctx, nil), "mh1") {
			t.Fatal("a run without MH1 records names MH1")
		}
	}
	if KindName("mh1") != "MH1" || kindNames["mh1"] != "MH1" {
		t.Fatal("mh1 not in the name map")
	}
}

// the whole 3 h sample when it is on this machine: the cross records' rows add up to the hour record's
func TestD53FullSample(t *testing.T) {
	b, err := os.ReadFile("/home/it/sniper-studies/sniper-predl7/engine_port/sample_mh1_records.jsonl")
	if err != nil {
		t.Skip("no full sample here")
	}
	M := NewModel(0, 100)
	M.FeedJSONL(bytes.Split(bytes.TrimSpace(b), []byte("\n")))
	m := M.D52.mh1
	if M.Bad != 0 || m == nil || m.cross.n != 4212 || m.cross.armedSlots != 5752 || m.cross.tries != [2]float64{17256, 28760} || m.hour.n != 1 {
		t.Fatalf("bad %d mh1 %+v", M.Bad, m)
	}
	for r, a := range m.hour.rows {
		c := m.cross.rows[r]
		if c == nil || c.Fills != a.Fills || !nearE(c.Pnl, a.Pnl, 1e-6) || !nearE(c.PnlC, a.PnlC, 1e-6) {
			t.Errorf("row %d: cross records %+v, hour record %+v", r, c, a)
		}
	}
	if p := M.D52.paper["predl7"]; p == nil || p.results != 98 {
		t.Fatalf("the sample's PD7 records: %+v", p)
	}
}
