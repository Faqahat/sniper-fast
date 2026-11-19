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

// dip52: a synthetic run with four arm kinds (T2 untagged, the re-arm, PD7 = "predl7", and an unknown fourth kind "s9arm"),
// record shapes from sniper-dip49 dip52-predl7 (pslive.rs / ps52_predl7.rs). A PD7 try's landing record carries NO kind (the
// engine tags only the re-arm's): its kind is its window's.
const (
	mT2 = "MintT2AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mRA = "MintRAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mP7 = "MintP7AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
	mS9 = "MintS9AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
)

var d52Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"presend_live_filter_state","fv":0,"fh":"aaaa0000","src":"start","state":{"quiet":"live","breaker":"log","skip2":"off","botdepth":"3:100","pause_window":"","predl7":"log"},"changed":{},"t":1795012346100000000}`,
	`{"ev":"presend_live_predl7_start","cfg":{"size":350000000,"k":11,"unguarded":false,"rule":"8c3fd1f0"},"mode":"log","fail_fee":5120,"wallets":1234,"listed":56,"t":1795012346200000000}`,
	// T2 window 1 (no kind): a failed try, a fill, +0.1, rent back
	`{"ev":"presend_live_arm","w":1,"mint":"` + mT2 + `","trig":{"pct":7.0,"sol":2.0},"t":1795012350000000000}`,
	`{"ev":"presend_attempt","dry":false,"guard_abort":{"kind":"predl7"},"path":"lane-a","sig":"A1","t":1795012350100000000,"w":1}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"6042","sig":"A1","t":1795012350200000000,"t_send":1795012350100000000,"w":1}`,
	`{"ev":"presend_attempt","dry":false,"path":"lane-b","sig":"A2","t":1795012350300000000,"w":1}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":0,"path":"lane-b","res":"ok","sig":"A2","t":1795012350400000000,"t_send":1795012350300000000,"w":1}`,
	`{"ev":"presend_live_fill","w":1,"mint":"` + mT2 + `","path":"lane-b","sig":"A2","sol_in":350000000,"t":1795012350400000000}`,
	`{"ev":"presend_live_disarm","w":1,"mint":"` + mT2 + `","why":"filled","t":1795012350500000000}`,
	`{"ev":"presend_live_close","w":1,"mint":"` + mT2 + `","result":"sold","exit_why":"time-limit"}`,
	`{"ev":"presend_live_realized","w":1,"mint":"` + mT2 + `","pnl":100000000,"src":"tx"}`,
	`{"ev":"presend_live_ata_close","mint":"` + mT2 + `","ok":true,"delta":2000000}`,
	// re-arm window 2
	`{"ev":"presend_live_arm","w":2,"mint":"` + mRA + `","kind":"rearm","front":[4,40],"dump":{"pct":8.0,"sol":1.0},"t":1795012360000000000}`,
	`{"ev":"presend_attempt","dry":false,"kind":"rearm","path":"lane-a","sig":"B1","t":1795012360100000000,"w":2}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"kind":"rearm","path":"lane-a","res":"6042","sig":"B1","t":1795012360200000000,"t_send":1795012360100000000,"w":2}`,
	`{"ev":"presend_live_fill","w":2,"mint":"` + mRA + `","kind":"rearm","path":"lane-a","sol_in":350000000,"spend":350000000,"t":1795012360300000000}`,
	`{"ev":"presend_live_disarm","w":2,"mint":"` + mRA + `","kind":"rearm","why":"filled","t":1795012360400000000}`,
	`{"ev":"presend_live_realized","w":2,"mint":"` + mRA + `","kind":"rearm","pnl":-50000000}`,
	// the control file turns PD7 live; a refused value later
	`{"ev":"presend_live_ledger_mode","ok":true,"dip52":{"predl7":"live"},"was":{"dip52":{"predl7":"log"}},"path":"/x/ctl.json","t":1795012365000000000}`,
	`{"ev":"presend_live_filter_state","fv":1,"fh":"bbbb1111","src":"control","state":{"quiet":"live","breaker":"log","skip2":"off","botdepth":"3:100","pause_window":"","predl7":"live"},"changed":{"predl7":["log","live"]},"t":1795012365100000000}`,
	`{"ev":"presend_live_ledger_mode","ok":false,"key":"predl7","err":"bad mode \"on\"","kept":"live","dip52":true,"t":1795012366000000000}`,
	// PD7 live window 3: three tries (holder check failed, unseen with no ack, ok), a fill, +0.03, rent back
	`{"ev":"presend_live_predl7_arm","mode":"live","mint":"` + mP7 + `","holder":"H1","slot":10,"k":11,"size":350000000,"armed_other":null,"w":3,"t":1795012370000000000}`,
	`{"ev":"presend_attempt","dry":false,"kind":"predl7","path":"lane-a","predl7":{"check":"amount"},"sig":"C1","spend":350000000,"t":1795012370100000000,"w":3}`,
	`{"ev":"presend_attempt","dry":false,"kind":"predl7","path":"lane-a","predl7":{"check":"closed"},"sig":"C2","spend":350000000,"t":1795012370110000000,"w":3}`,
	`{"ev":"presend_attempt","dry":false,"kind":"predl7","path":"lane-b","predl7":{"check":"amount"},"sig":"C3","spend":350000000,"t":1795012370120000000,"w":3}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":6000,"path":"lane-a","res":"predl7_holder","sig":"C1","t":1795012370200000000,"t_send":1795012370100000000,"w":3}`,
	`{"ack":null,"ev":"presend_attempt_land","fee":0,"path":"lane-a","res":"unseen","sig":"C2","t_send":1795012370110000000,"w":3}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":0,"path":"lane-b","res":"ok","sig":"C3","t":1795012370300000000,"t_send":1795012370120000000,"w":3}`,
	`{"ev":"presend_live_fill","w":3,"mint":"` + mP7 + `","kind":"predl7","predl7":{"holder":"H1","arm_slot":10},"path":"lane-b","sol_in":350000000,"spend":350000000,"t":1795012370300000000}`,
	`{"ev":"presend_live_disarm","w":3,"mint":"` + mP7 + `","kind":"predl7","predl7":{"holder":"H1"},"why":"filled","t":1795012370400000000}`,
	`{"ev":"presend_live_close","w":3,"mint":"` + mP7 + `","kind":"predl7","result":"sold","exit_why":"time-limit"}`,
	`{"ev":"presend_live_realized","w":3,"mint":"` + mP7 + `","kind":"predl7","predl7":{"holder":"H1"},"pnl":30000000}`,
	`{"ev":"presend_live_ata_close","mint":"` + mP7 + `","ok":true,"delta":2039280}`,
	`{"ev":"presend_live_predl7_result","mode":"live","mint":"` + mP7 + `","holder":"H1","result":"dump","armed_slots":2,"tries":22,"try_fee":5120,"try_cost":0.00011264,"size":350000000,"w":3,"dump":{"slot":11,"crossed":true},"fills":{"10|0.35":{"fill":true,"place":1,"pnl":[0.02,0.01,0.005]},"20|0.35":{"fill":false,"why":"limit"},"10|0.69":{"fill":true,"pnl":[0.04,0.02,0.01]}},"xcross":{"above_half":true,"slot":11,"paper":{"10|0.35":{"fill":true,"pnl":[-0.01,-0.02,-0.03]}}},"t":1795012371000000000}`,
	`{"ev":"presend_live_predl7_arm","mode":"live","mint":"MintP8","holder":"H2","slot":20,"k":11,"size":350000000,"armed_other":"t2","live_skip":"armed_other","t":1795012372000000000}`,
	`{"ev":"presend_live_predl7_result","mode":"live","mint":"MintP8","holder":"H2","result":"no_dump","armed_slots":20,"tries":220,"try_fee":5120,"try_cost":0.0011264,"size":350000000,"live_skip":"armed_other","armed_other":"t2","fills":{},"t":1795012373000000000}`,
	// an unknown fourth kind: nothing in dipmon names it
	`{"ev":"presend_attempt","dry":false,"kind":"s9arm","path":"lane-c","sig":"D1","t":1795012380100000000,"w":4}`,
	`{"ack":503,"ev":"presend_attempt_land","fee":7000,"path":"lane-c","res":"6042","sig":"D1","t":1795012380200000000,"t_send":1795012380100000000,"w":4}`,
	`{"ev":"presend_live_fill","w":4,"mint":"` + mS9 + `","kind":"s9arm","path":"lane-c","sol_in":350000000,"t":1795012380300000000}`,
	`{"ev":"presend_live_disarm","w":4,"mint":"` + mS9 + `","kind":"s9arm","why":"expired","t":1795012380400000000}`,
	`{"ev":"presend_live_realized","w":4,"mint":"` + mS9 + `","kind":"s9arm","pnl":-10000000}`,
	// records dipmon has never heard of
	`{"ev":"presend_live_zzz_new","kind":"predl7","x":{"kind":"rearm"},"t":1795012381000000000}`,
	`{"ev":"totally_new_record","kind":"predl7","w":3,"fee":999999}`,
	`{"ev":"presend_live_probe_arm","mode":"log","w":9,"t":1795012381100000000}`,
	`{"ev":"presend_live_b43_start","cfg":{"size":1},"mode":"x","t":1795012381200000000}`,
}

func d52Model(t *testing.T, recs []string) *Model {
	M := NewModel(0, 100)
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

func d52View(M *Model) (*View, *Ctx) {
	ctx := &Ctx{Src: &Source{Model: M, TJ: NewTail("/nonexistent"), TL: NewTail("/nonexistent")}, Price: NewPrice(100, false), FixedNow: 1795012400}
	return BuildView(ctx, -1), ctx
}

func d52Sec(R *D52Report, key string) *D43Section {
	for _, s := range R.Sections {
		if s.Key == key {
			return s
		}
	}
	return nil
}

func TestD52Kinds(t *testing.T) {
	M := d52Model(t, d52Recs)
	v, ctx := d52View(M)
	const (
		t2Net = 100000000 + 2000000 - 5000
		raNet = -50000000 - 5000
		p7Net = 30000000 + 2039280 - 6000
		s9Net = -10000000 - 7000
	)
	if v.Total != t2Net+raNet+p7Net+s9Net || v.PS.Net != v.Total {
		t.Fatalf("total %d (pre-send %d), want %d", v.Total, v.PS.Net, t2Net+raNet+p7Net+s9Net)
	}
	rows, tot := v.KindRows()
	type want struct {
		kind, name                   string
		fills, wins, real, rent, fee int64
		feeN, net, sent              int64
	}
	ws := []want{{"t2", "T2", 1, 1, 100000000, 2000000, 5000, 1, t2Net, 2}, {"rearm", "RA", 1, 0, -50000000, 0, 5000, 1, raNet, 1},
		{"predl7", "PD7", 1, 1, 30000000, 2039280, 6000, 1, p7Net, 3}, {"s9arm", "S9ARM", 1, 0, -10000000, 0, 7000, 1, s9Net, 1}}
	if len(rows) != len(ws) {
		t.Fatalf("rows %d: %+v", len(rows), rows)
	}
	var sum int64
	for i, w := range ws {
		r := rows[i]
		if r.Kind != w.kind || r.Name != w.name || r.Fills != w.fills || r.Wins != w.wins || r.Real != w.real || r.Rent != w.rent || r.Fees != w.fee ||
			r.FeeN != w.feeN || r.Net != w.net || r.Sent != w.sent {
			t.Errorf("row %d: %+v, want %+v", i, r, w)
		}
		sum += r.Net
	}
	if sum != tot.Net || tot.Net != v.PS.Net || tot.Fills != 4 || tot.Sent != 7 {
		t.Fatalf("rows sum %d, total %+v", sum, tot)
	}
	// T2's own figures (the snapshot's "pre-send ... T2:" line) carry no other kind's part
	if v.T2.Fills != 1 || v.T2.Net != t2Net || v.T2.Closed != 1 || v.RA.Net != raNet {
		t.Fatalf("T2 %+v RA net %d", v.T2, v.RA.Net)
	}
	// a tagged kind's window ends are its own (the engine keeps them out of T2's counters)
	if n := v.PS.Disarms.Get("filled"); n != 1 || v.PS.Disarms.Get("expired") != 0 {
		t.Fatalf("T2 disarms: filled %d expired %d", n, v.PS.Disarms.Get("expired"))
	}
	p7 := v.Kinds[0]
	if p7.Kind != "predl7" || p7.Res.Get("predl7_holder") != 1 || p7.Res.Get("unseen") != 1 || p7.Res.Get("ok") != 1 || p7.Ends.Get("filled") != 1 {
		t.Fatalf("PD7 live %+v", p7)
	}
	// the trades' tags
	tags := map[string]string{}
	for _, tr := range v.Trades {
		tags[tr.Mint] = KindTag(tr)
	}
	if tags[mT2] != "T2" || tags[mRA] != "RA" || tags[mP7] != "PD7" || tags[mS9] != "S9ARM" {
		t.Fatalf("tags %v", tags)
	}
	txt := SnapshotText(v, ctx, 110)
	var pnl []string
	for _, l := range strings.Split(txt, "\n") {
		if strings.Contains(l, "RUN P&L") {
			pnl = append(pnl, l)
		}
	}
	if len(pnl) != 1 || !strings.HasPrefix(pnl[0], "RUN P&L   +0.0740 SOL  +$7.40") { // the one line scripts grep for
		t.Fatalf("RUN P&L lines %q", pnl)
	}
	for _, s := range []string{"pre-send  +0.1020 SOL", "T2: 1 fills, 1 wins", "re-arm    -0.0500 SOL", "PD7       +0.0320 SOL", "S9ARM     -0.0100 SOL",
		"dip52     P&L BY ARM KIND", "PD7 live: tries sent 3", "dense front (dip51; windows armed with \"front\" slots:k, whole file): RA 4:40 1", "predl7_holder 1", "PD7 " + mP7[:8], "S9ARM " + mS9[:8], "T2  " + mT2[:8], "RA  " + mRA[:8]} {
		if !strings.Contains(txt, s) {
			t.Errorf("snapshot lacks %q", s)
		}
	}
	js := SnapshotJSON(v, ctx, nil)
	for _, s := range []string{`"dip52"`, `"kind": "s9arm"`, `"name": "PD7"`, `"paper_predl7"`, `"lanes"`, `"control"`} {
		if !strings.Contains(js, s) {
			t.Errorf("JSON lacks %s", s)
		}
	}
	if !v.D52.Any52 {
		t.Fatal("Any52 false on a dip52 run")
	}
}

func TestD52PaperLanesControl(t *testing.T) {
	M := d52Model(t, d52Recs)
	v, _ := d52View(M)
	R := v.D52
	p := M.D52.paper["predl7"]
	if p == nil || len(M.D52.paperOrd) != 1 { // probe_arm / b43_start / zzz_new are not arm kinds
		t.Fatalf("paper kinds %v", M.D52.paperOrd)
	}
	if p.arms != 2 || p.armsLiveW != 1 || p.results != 2 || p.resBy.Get("dump") != 1 || p.resBy.Get("no_dump") != 1 || p.crossed != 1 || p.armedSlots != 22 ||
		p.tries != 242 || math.Abs(p.tryCost-0.00123904) > 1e-12 || p.xcross != 1 || p.armSkip.Get("armed_other") != 1 || p.resOther.Get("t2") != 1 || p.lastMode != "live" {
		t.Fatalf("paper %+v", p)
	}
	c := p.cells["0.35"][10]
	if c == nil || c.Fills != 1 || c.Pnl != [3]float64{0.02, 0.01, 0.005} || p.cells["0.35"][20].Fills != 0 || p.cells["0.69"][10].Pnl[0] != 0.04 || p.xcells["0.35"][10].Pnl[1] != -0.02 {
		t.Fatalf("cells %+v", p.cells)
	}
	s := d52Sec(R, "paper_predl7")
	if s == nil || !strings.Contains(s.Title, "PD7 PAPER") || !strings.Contains(s.Title, "never part of the run total") {
		t.Fatalf("paper section %+v", s)
	}
	txt := strings.Join(s.Lines, "\n")
	for _, x := range []string{"mode LIVE", "size 0.350 SOL", "11 tries per armed slot", "list 1,234 wallets (56 listed)", "would-arms 2", "windows ended 2: dump 1",
		"hit rate (dumps / windows) 50.0%", "would-send tries 242, cost 0.001239 SOL", "PAPER gross at 0.35 SOL", "the other size in the records, 0.69 SOL",
		"holder ABOVE half", "1 windows", "live windows armed 1, NOT armed live: armed_other 1"} {
		if !strings.Contains(txt, x) {
			t.Errorf("paper lines lack %q:\n%s", x, txt)
		}
	}
	// the paper is not in the run P&L: the same run without the paper records has the same total
	var noPaper []string
	for _, r := range d52Recs {
		if !strings.Contains(r, `"ev":"presend_live_predl7_`) {
			noPaper = append(noPaper, r)
		}
	}
	if v2, _ := d52View(d52Model(t, noPaper)); v2.Total != v.Total {
		t.Fatalf("the paper moved the run P&L: %d vs %d", v2.Total, v.Total)
	}
	// lanes: sent, landing records, unseen, non-200 acks, fills
	want := map[string][5]int64{"lane-a": {4, 4, 1, 1, 1}, "lane-b": {2, 2, 0, 0, 2}, "lane-c": {1, 1, 0, 1, 1}}
	rows := M.D52.laneRows()
	if len(rows) != 3 {
		t.Fatalf("lanes %+v", rows)
	}
	for _, r := range rows {
		if r.All != want[r.Name] || r.Win != want[r.Name] || r.Alert {
			t.Errorf("lane %s: %+v, want %v", r.Name, r, want[r.Name])
		}
	}
	// control: the newest filter state's modes, PD7's mode and its changes
	cs := d52Sec(R, "control")
	if cs == nil {
		t.Fatal("no control section")
	}
	ct := strings.Join(cs.Lines, "\n")
	for _, x := range []string{"filter state fv 1 (bbbb1111)", "LIVE (2): predl7 quiet", "LOG (1): breaker", "OFF (1): skip2", `PD7 (key "predl7"): LIVE`, "log -> live", "REFUSED"} {
		if !strings.Contains(ct, x) {
			t.Errorf("control lacks %q:\n%s", x, ct)
		}
	}
}

// TestD52Sample: the PD7 paper block from 2 h of real log-mode records (engine_port/sample_predl7_records.jsonl; the figures
// checked against an independent sum of the file).
func TestD52Sample(t *testing.T) {
	b, err := os.ReadFile(filepath.Join("testdata", "dip52", "sample_predl7_records.ndjson"))
	if err != nil {
		t.Fatal(err)
	}
	M := NewModel(0, 100)
	M.FeedJSONL(bytes.Split(bytes.TrimSpace(b), []byte("\n")))
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	v, ctx := d52View(M)
	p := M.D52.paper["predl7"]
	if p == nil || p.arms != 61 || p.results != 61 || p.resBy.Get("dump") != 59 || p.resBy.Get("no_dump") != 2 || p.crossed != 31 || p.armedSlots != 257 || p.tries != 2827 ||
		math.Abs(p.tryCost-0.014474) > 5e-7 || p.xcross != 6 || p.size != 690000000 {
		t.Fatalf("paper %+v", p)
	}
	type row struct {
		fills int64
		pnl   [3]float64
	}
	want := map[int]row{5: {30, [3]float64{0.2005, -0.1248, -0.4456}}, 10: {27, [3]float64{0.0650, -0.2099, -0.4809}}, 20: {27, [3]float64{0.0304, -0.2357, -0.4980}},
		40: {24, [3]float64{-0.1165, -0.3229, -0.5264}}, 80: {20, [3]float64{-0.4039, -0.4942, -0.5836}}, 150: {18, [3]float64{-0.5001, -0.5543, -0.6080}},
		-1: {17, [3]float64{-0.5588, -0.6184, -0.6775}}}
	for r, w := range want {
		c := p.cells["0.69"][r]
		if c == nil || c.Fills != w.fills || c.N != 59 {
			t.Fatalf("row %d: %+v", r, c)
		}
		for i := range w.pnl {
			if math.Abs(c.Pnl[i]-w.pnl[i]) > 5e-5 {
				t.Errorf("row %d pnl[%d] %.5f, want %.4f", r, i, c.Pnl[i], w.pnl[i])
			}
		}
	}
	if x := p.xcells["0.69"][10]; x == nil || x.Fills != 5 || math.Abs(x.Pnl[0]+0.1966) > 5e-5 || math.Abs(x.Pnl[1]+0.2380) > 5e-5 {
		t.Fatalf("xcross row 10 %+v", x)
	}
	txt := SnapshotText(v, ctx, 110)
	for _, s := range []string{"RUN P&L   +0.0000 SOL", "dip52     PD7 PAPER", "would-arms 61 (log 61)", "hit rate (dumps / windows) 96.7%", "would-send tries 2,827, cost 0.014474 SOL",
		"10        27   +0.0650   -0.2099   -0.4809", "next      17   -0.5588", "ABOVE half (xcross = what a try WITHOUT the holder check would have bought): 6 windows",
		"row 10: 5 fills, x1.0 -0.1966, x0.8 -0.2380"} {
		if !strings.Contains(txt, s) {
			t.Errorf("snapshot lacks %q", s)
		}
	}
	if v.Total != 0 || v.PS.Active {
		t.Fatalf("paper records made a run P&L: total %d, pre-send active %v", v.Total, v.PS.Active)
	}
}

// TestD52Old: a run without any dip52 record keeps its figures; the new sections say nothing about PD7.
func TestD52Old(t *testing.T) {
	M := v5Model(t)
	v, ctx := d52View(M)
	if len(v.Kinds) != 0 || v.D52 == nil || v.D52.Any52 || len(M.D52.paperOrd) != 0 {
		t.Fatalf("old run: kinds %v any52 %v paper %v", v.Kinds, v.D52.Any52, M.D52.paperOrd)
	}
	rows, tot := v.KindRows()
	if len(rows) != 2 || rows[0].Name != "T2" || rows[1].Name != "RA" || rows[0].Net+rows[1].Net != tot.Net || rows[0].Net != v.T2.Net || rows[1].Net != v.RA.Net {
		t.Fatalf("rows %+v total %+v", rows, tot)
	}
	txt := SnapshotText(v, ctx, 110)
	if strings.Contains(txt, "PD7") || strings.Contains(txt, "PAPER (log records") {
		t.Fatalf("an old run's snapshot names PD7:\n%s", txt)
	}
	NoV4 = true
	defer func() { NoV4 = false }()
	if v3, _ := d52View(v5Model(t)); v3.D52 != nil {
		t.Fatal("DIPMON_V3: dip52 sections still there")
	}
}

// TestD52Garbage: cut, wrong-typed and unknown dip52 records never panic and never move the run P&L.
func TestD52Garbage(t *testing.T) {
	M0 := d52Model(t, d52Recs)
	v0, _ := d52View(M0)
	extra := []string{`{"ev":"presend_live_predl7_result","result":5,"fills":[1,2],"xcross":"x","size":"big","tries":{}}`,
		`{"ev":"presend_live_predl7_result","fills":{"10|0.35":7,"x":{"fill":"yes"},"|":{"fill":true,"pnl":"z"},"abc|0.35":{"fill":true}}}`,
		`{"ev":"presend_live_predl7_arm","mode":7,"w":"x"}`, `{"ev":"presend_live_predl7_start","cfg":[1],"mode":null}`, `{"ev":"presend_live__result","result":"dump"}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip52":"live","was":7}`, `{"ev":"presend_live_ledger_mode","ok":false}`, `{"ev":"presend_live_ledger_mode","dip99":{"k":{"a":[1]}},"was":{"dip99":5}}`,
		`{"ev":"presend_attempt","dry":false,"kind":7,"path":9,"w":"x","t":"y"}`, `{"ev":"presend_attempt_land","kind":{"a":1},"w":[1],"ack":"200","path":"\"q\\"}`,
		`{"ev":"presend_live_fill","kind":7,"w":5,"mint":"Z"}`, `{"ev":"presend_live_disarm","kind":"","w":6}`, `{"ev":"run_end","predl7":{"arms":1,"results":{},"paper":7},"presend_live":{"predl7":"x"}}`,
		`{"ev":"some_future_record","kind":"predl7","fills":{"10|0.35":{"fill":true,"pnl":[9,9,9]}}}`, strings.Repeat(`{"ev":"presend_live_predl7_result",`, 50)}
	r := rand.New(rand.NewSource(52))
	var lines [][]byte
	for i := 0; i < 3000; i++ {
		b := []byte(extra[r.Intn(len(extra))])
		if r.Intn(3) == 0 && len(b) > 2 {
			b = b[:r.Intn(len(b))]
		}
		lines = append(lines, b)
	}
	M := NewModel(0, 100)
	var ls [][]byte
	for _, x := range d52Recs {
		ls = append(ls, []byte(x))
	}
	M.FeedJSONL(ls)
	M.FeedJSONL(lines)
	v, ctx := d52View(M)
	_ = SnapshotJSON(v, ctx, nil)
	txt := SnapshotText(v, ctx, 110)
	if !strings.Contains(txt, "RUN P&L   +0.0740 SOL") || v.Total != v0.Total {
		t.Fatalf("garbage moved the run P&L: %d vs %d", v.Total, v0.Total)
	}
	for _, line := range lines { // the scanner alone, on every cut
		scanTop(line, func(k, v []byte, s bool) {})
		_ = tryTopOf(line)
	}
}

func TestScanTop(t *testing.T) {
	got := map[string]string{}
	scanTop([]byte(`{"a":{"kind":"x","w":[1,{"kind":"y"}]},"b":"q\"}{","kind":"predl7" , "n":[{"w":9}],"w": 12,"z":null,"f":-1.5e3}`), func(k, v []byte, s bool) {
		got[string(k)] = string(v)
		if s {
			got[string(k)] += "|s"
		}
	})
	want := map[string]string{"b": `q\"}{|s`, "kind": "predl7|s", "w": "12", "z": "null", "f": "-1.5e3"}
	if len(got) != len(want) {
		t.Fatalf("got %v", got)
	}
	for k, v := range want {
		if got[k] != v {
			t.Errorf("%s: %q, want %q", k, got[k], v)
		}
	}
	x := tryTopOf([]byte(`{"ack":200,"guard_abort":{"kind":"predl7","w":5},"path":"lane-a","t_send":7,"w":3}`))
	if x.kind != "" || !x.hasW || x.w != 3 || x.path != "lane-a" || x.tSend != 7 || !x.ack200 {
		t.Fatalf("tryTop %+v", x)
	}
	for k, n := range map[string]string{"": "T2", "t2": "T2", "rearm": "RA", "predl7": "PD7", "s9arm": "S9ARM"} {
		if KindName(k) != n {
			t.Errorf("KindName(%q) = %q", k, KindName(k))
		}
	}
}
