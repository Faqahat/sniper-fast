package core

import (
	"math"
	"os"
	"strings"
	"testing"
)

// dip98 SIZE BY FLAGS (dipmon-go-98): the table from the trades' own "fsz" fields, by arm and flag class, at today's size and at the bigger one;
// the replays of the other size and of E1; what must be seen at once (held, its own stop, no flags); the P&L of a bigger fill at its own spend; no
// record of the part = no block.
func TestD98Size(t *testing.T) {
	st := func(mode, state, held, budget string) string {
		return `{"ev":"flag_size_status","mode":"` + mode + `","asked":{"flag_size":"live","flag_size_one":null,"flag_size_both":0.75,"flag_size_max":0.8,"flag_size_arms":["T2","RA"],"flag_size_loss_cap":0.3,"flag_size_max_fills":100,"flag_size_one_log":0.75,"e1_exit":"log","e1_min_buyers":4,"e1_before":0.5,"e1_after":0.6,"e1_hold_slots":5.0,"e1_stop":0.2},` +
			`"held":` + held + `,"budget":` + budget + `,"state":"` + state + `","cap":1.0,"big":{"fills":2,"pnl":31000000},"windows":1,"no_room":0,"errors":0,"changes":2,"us_slot":[1.0,2.0],"us_task":[9.0,20.0],"by":{},"e1":{"mode":"log"},"t":1798100060000000000}`
	}
	fill := func(w, kind, cls, used string) string {
		k := ""
		if kind != "" {
			k = `"kind":"` + kind + `",`
		}
		return `{"ev":"presend_live_fill","w":` + w + `,"n":3,"mint":"Mint` + w + `","sig":"S` + w + `","slot":485000100,"idx":7,` + k + `"tokens":1000,"sol_in":480000000,"spend":` + used + `,"fee":5000,"tip":200000,"fsz":{"cls":"` + cls + `","slot":485000099,"score":0.01,"st":485000097,"str":0.05,"base":490000000,"want":` + used + `,"used":` + used + `},"t":1798100001000000000}`
	}
	rz := func(w, kind, cls, used, pnl string) string {
		k := ""
		if kind != "" {
			k = `"kind":"` + kind + `",`
		}
		return `{"ev":"presend_live_realized","w":` + w + `,"pid":` + w + `,` + k + `"mint":"Mint` + w + `","pnl":` + pnl + `,"fsz":{"cls":"` + cls + `","base":490000000,"want":` + used + `,"used":` + used + `},"t":1798100003000000000}`
	}
	recs := []string{
		`{"ev":"run_start","t":1798100000000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip98":{"flag_size":"live"},"mode":"live","was":"log","path":"/root/dip/ledger_control_r147.json","t":1798100000100000000}`,
		`{"ev":"flag_size_state","state":"ok","was":null,"mode":"live","t":1798100000100000000}`,
		fill("1", "", "both", "750000000"), rz("1", "", "both", "750000000", "60000000"),
		fill("2", "rearm", "both", "750000000"), rz("2", "rearm", "both", "750000000", "-29000000"),
		fill("3", "rearm", "s2", "490000000"), rz("3", "rearm", "s2", "490000000", "9800000"),
		fill("4", "rearm", "rec", "490000000"), rz("4", "rearm", "rec", "490000000", "-4900000"),
		fill("5", "rearm", "none", "490000000"), rz("5", "rearm", "none", "490000000", "-49000000"),
		`{"ev":"flag_size_alt","w":1,"kind":"T2","cls":"both","spend":750000000,"at":490000000,"plain":-16000000,"cautious":-20000000,"t":1}`,
		`{"ev":"flag_size_alt","w":3,"kind":"rearm","cls":"s2","spend":490000000,"at":750000000,"plain":4000000,"cautious":-1000000,"t":1}`,
		`{"ev":"flag_size_alt","w":4,"kind":"rearm","cls":"rec","spend":490000000,"at":750000000,"plain":-2000000,"cautious":-3000000,"t":1}`,
		`{"ev":"e1_exit","w":1,"kind":"T2","cls":"both","n_slot":5,"n_win":6,"hit":true,"rule":true,"plain":10000000,"cautious":2000000,"after5":{"buy_sol":2000000000,"sell_sol":500000000,"buys":4,"sells":1},"t":1}`,
		`{"ev":"e1_exit","w":2,"kind":"rearm","cls":"both","n_slot":5,"n_win":6,"hit":true,"rule":true,"plain":-2000000,"cautious":-6000000,"after5":{"buy_sol":1000000000,"sell_sol":1500000000,"buys":2,"sells":3},"t":1}`,
		`{"ev":"e1_exit","w":5,"kind":"rearm","cls":"none","n_slot":1,"n_win":1,"hit":false,"rule":false,"plain":-7000000,"cautious":-7000000,"after5":{"buy_sol":0,"sell_sol":0,"buys":0,"sells":0},"t":1}`,
		`{"ev":"e1_exit","w":6,"kind":"rearm","mint":"M","slot":1,"idx":2,"no":"no_sale","t":1}`,
		st("live", "ok", "false", "null"),
	}
	txt, sec, R, _ := d90Text(t, recs, "d98size")
	t.Log("\n" + strings.Join(sec.Lines, "\n"))
	for _, w := range []string{"LIVE", "both flags 0.75, one flag today's size (0.75 written down), at most 0.8", "T2 + RA", "enlarged fills 2 of 100, their result +0.0310", "(stop at -0.3)",
		"T2  both flags  today's size: - ", "bigger: 1 fills, wins 1/1, +8.0 %, +0.0600", "RA  both flags  today's size: - ", "bigger: 1 fills, wins 0/1, -3.9 %, -0.0290", "RA  one flag    today's size: 2 fills, wins 1/2, +0.5 %, +0.0049",
		"RA  no flag     today's size: 1 fills, wins 0/1, -10.0 %, -0.0490", "the enlarged fills at today's size instead: 1 fills, a fill: plain -0.01600", "one flag at 0.750 instead: 2 fills, a fill: plain +0.00100 (se 0.00300), cautious -0.00200 (se 0.00100)",
		"many buyers beside us and a flag, sold 5 slots after the buy instead: 2 fills, a fill: plain +0.00400 (se 0.00600), cautious -0.00200 (se 0.00400)", "others bought 1.50 and sold 1.00 ", "E1's other fills, sold 5 slots after the buy instead: 1 fills, a fill: plain -0.00700",
		"fills without a replay: no_sale 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("warnings on a healthy part: %v", sec.Tones)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, "flag_size") {
		t.Errorf("CONTROL STATE without the part's mode:\n%s", ctl)
	}
	for _, k := range []string{"d90bn1", "d92rec1", "d91rec", "d94sp1", "d95pool"} {
		if d52Sec(R, k) != nil {
			t.Errorf("another part's block (%s) without a record of it", k)
		}
	}
	// what must be seen at once
	txt, sec, _, _ = d90Text(t, append(append([]string{}, recs...), `{"ev":"flag_size_budget","why":"flag_size_loss_cap","what":"enlarged fills realized -0.3100 SOL, the cap is -0.3000","fills":9,"pnl":-310000000,"t":1}`,
		`{"ev":"flag_size_state","state":"records_closed","was":"ok","mode":"log","t":1}`, st("log", "records_closed", "true", `"flag_size_loss_cap"`)), "d98size")
	for _, w := range []string{"HELD at log since the first read", "ITS OWN STOP REACHED (flag_size_loss_cap: enlarged fills realized -0.3100 SOL", "NO FLAGS (the record list or its stream is stale): every try at today's size"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 3 {
		t.Errorf("tones %v", sec.Tones)
	}
	// run_end is the last word
	end := strings.Replace(st("log", "ok", "false", "null"), `"ev":"flag_size_status",`, "", 1)
	_, sec, _, _ = d90Text(t, append(append([]string{}, recs...), `{"ev":"run_end","presend_live":{"dip98_flag_size":`+end+`},"t":1798100070000000000}`), "d98size")
	if v, _ := sec.JSON.Get("source"); v != "run_end" || !strings.HasPrefix(sec.Lines[0], "LOG") {
		t.Errorf("run_end: %v %v", v, sec.Lines[0])
	}
	// a bigger fill is booked at its own spend; without the part's fields nothing changes
	M := d52Model(t, recs)
	v, _ := d52View(M)
	n := 0
	for _, tr := range v.Trades {
		if tr.Mint == "Mint1" {
			n++
			if tr.Spend.Int() != 750000000 {
				t.Errorf("the trade's spend %v", tr.Spend.Int())
			}
		}
	}
	if n != 1 {
		t.Errorf("trade 1 seen %d times", n)
	}
	if math.Abs(float64(v.Total)+13100000) > 1 {
		t.Errorf("the run's total %v: only the real results count, no replay", v.Total)
	}
	M = d52Model(t, recs[:1])
	v, _ = d52View(M)
	if d52Sec(M.D52.Report(v, M), "d98size") != nil {
		t.Error("a block without a record")
	}
}

// the engine's own records (dip98_e1_and_the_other_size_after_a_fill with DIP98_RECS_OUT): the block reads what the engine writes
func TestD98EngineRecs(t *testing.T) {
	b, err := os.ReadFile("testdata/dip98_engine_recs.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	recs := append([]string{`{"ev":"run_start","t":1798100000000000000}`}, strings.Split(strings.TrimSpace(string(b)), "\n")...)
	txt, sec, _, _ := d90Text(t, recs, "d98size")
	t.Log("\n" + strings.Join(sec.Lines, "\n"))
	for _, w := range []string{"LOG", "RA  both flags  today's size: ", "RA  one flag    today's size: 1 fills", "both flags at 0.750 instead: 2 fills", "one flag at 0.750 instead: 1 fills", "many buyers beside us and a flag, sold 5 slots after the buy instead: 2 fills", "fills without a replay: no_sale 1, parts 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("tones %v", sec.Tones)
	}
}
