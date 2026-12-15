package core

import (
	"flag"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

var update79 = flag.Bool("update79", false, "rewrite the dip79 golden block (testdata/golden79)")

const d79Table = "BuyA1tTab1e11111111111111111111111111111111"

// dip79: synthetic records in the engine's own formats (ps79_cx2.rs, ps79_alt.rs and their tests): a "live" at the first read HELD at log;
// the study's MIXED set (CROWDEXIT's 8 + 4 recent buyers, abort at 3); the buy table read and switched on, then its landing A/B; four T2 /
// re-arm fills (two flagged, two passed) with their realized results; tries / landings marked "alt"; then live with two thresholds: a
// failed guard check (the program on chain is v0.4), a passed one, two tries that carried the wide guard, a group-A guard abort, a
// refused key, run_end.
var d79Recs = []string{
	`{"ev":"run_start","t":1797300000000000000}`,
	`{"dip79":true,"err":"held","ev":"presend_live_ledger_mode","key":"crowdexit2","kept":"log","ok":false,"path":"/x/ctl.json","t":1797300000100000000}`,
	`{"dip79":{"crowdexit2":"log"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797300000200000000,"was":{"dip79":{"crowdexit2":"off"}}}`,
	`{"dip79":{"crowdexit2_base":"cx","crowdexit2_k":3,"crowdexit2_n":8,"crowdexit2_recent":4},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797300000300000000,` +
		`"was":{"dip79":{"crowdexit2_base":"band","crowdexit2_k":4,"crowdexit2_n":16,"crowdexit2_recent":0}}}`,
	`{"dip79":{"buy_alt":"` + d79Table + `"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797300000400000000,"was":{"dip79":{"buy_alt":null}}}`,
	`{"ab":false,"authority":null,"ev":"buy_alt_table","frozen":true,"last_extended_slot":400,"ll_need":13631488,"n_addrs":11,"ok":true,"other":["A7hAgCzFw14fejgCp387JUJRMNyz4j89JKnhtKU8piqW","5YxQFdt3Tr9zJLvkFccqXVUwhdTWJQc1fFg2YPbxvxEu"],` +
		`"reload":false,"slot":500,"t":1797300000500000000,"table":"` + d79Table + `","taken":[["pump global","4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf",0],["WSOL mint","So11111111111111111111111111111111111111112",1],` +
		`["Token-2022 program","TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb",2],["Token program","TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA",3],["pump fee config","8Wf5TiAheLUqBrKXeYg2JtAFFMWtKdG2BSFgqUcPVwTt",4],` +
		`["pump event authority","Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1",5],["our WSOL token account","Wso1",6],["our pump volume accumulator","Uva1",7],["guard allowlist account","GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp",9]]}`,
	`{"dip79":{"buy_alt_ab":"on"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797300000600000000,"was":{"dip79":{"buy_alt_ab":"off"}}}`,
	// the A/B: window 22 / 23 (id mod 4 = 2, 3) with the table, 24 / 25 without; tries, landings
	`{"alt":true,"bytes":656,"ev":"presend_attempt","mint":"MintW22","n":1,"path":"lane-a","sig":"A1","slot":700,"t":1797300001000000000,"w":22}`,
	`{"alt":true,"bytes":656,"ev":"presend_attempt","mint":"MintW22","n":2,"path":"lane-a","sig":"A2","slot":700,"t":1797300001010000000,"w":22}`,
	`{"alt":true,"bytes":656,"ev":"presend_attempt","kind":"rearm","mint":"MintW23","n":1,"path":"lane-a","sig":"A3","slot":701,"t":1797300001020000000,"w":23}`,
	`{"alt":false,"bytes":901,"ev":"presend_attempt","mint":"MintW24","n":1,"path":"lane-a","sig":"B1","slot":702,"t":1797300001030000000,"w":24}`,
	`{"alt":false,"bytes":901,"ev":"presend_attempt","mint":"MintW24","n":2,"path":"lane-a","sig":"B2","slot":702,"t":1797300001040000000,"w":24}`,
	`{"alt":false,"bytes":901,"ev":"presend_attempt","mint":"MintW25","n":1,"path":"lane-a","sig":"B3","slot":703,"t":1797300001050000000,"w":25}`,
	`{"ack":200,"alt":true,"ev":"presend_attempt_land","fee":5000,"idx":120,"path":"lane-a","res":"ok","send_slot":700,"sig":"A1","slot":700,"t":1797300001100000000,"w":22}`,
	`{"ack":200,"alt":true,"ev":"presend_attempt_land","fee":5000,"idx":310,"path":"lane-a","res":"ata_exists","send_slot":700,"sig":"A2","slot":701,"t":1797300001110000000,"w":22,` +
		`"crowdexit2":{"name":"CROWDEXIT2","mode":"log","n":12,"below":4,"would_abort":true,"k":3,"parts":[8,0,4],"set":[]}}`,
	`{"ack":200,"alt":true,"ev":"presend_attempt_land","fee":5000,"idx":80,"path":"lane-a","res":"ok","send_slot":701,"sig":"A3","slot":701,"t":1797300001120000000,"w":23}`,
	`{"ack":200,"alt":false,"ev":"presend_attempt_land","fee":5000,"idx":200,"path":"lane-a","res":"ok","send_slot":702,"sig":"B1","slot":702,"t":1797300001130000000,"w":24}`,
	`{"alt":false,"ev":"presend_attempt_land","fee":0,"path":"lane-a","res":"unseen","send_slot":702,"sig":"B2","t":1797300001140000000,"w":24}`,
	`{"ack":200,"alt":false,"ev":"presend_attempt_land","fee":5000,"idx":400,"path":"lane-a","res":"ok","send_slot":703,"sig":"B3","slot":704,"t":1797300001150000000,"w":25}`,
	// T2 w22: flagged (3 of the 12 below: the recent buyers left), loses 0.25
	`{"alt":true,"ev":"presend_live_fill","mint":"MintW22","sig":"A1","slot":700,"sol_in":650000000,"spend":650000000,"t":1797300001200000000,"tokens":1000,"w":22,` +
		`"crowdexit":{"name":"CROWDEXIT","mode":"live","n":8,"below":0,"would_abort":false,"k":3,"set":[]},` +
		`"crowdexit2":{"name":"CROWDEXIT2","mode":"log","n":12,"below":3,"would_abort":true,"k":3,"parts":[8,0,4],"set":[["W1",1.2,0.0],["W2",0.25,0.0],["W3",0.22,0.0]]}}`,
	`{"ev":"presend_live_realized","mint":"MintW22","pnl":-250000000,"t":1797300002000000000,"w":22}`,
	// re-arm w23: flagged, wins 0.04
	`{"alt":true,"ev":"presend_live_fill","kind":"rearm","mint":"MintW23","sig":"A3","slot":701,"sol_in":650000000,"spend":650000000,"t":1797300001300000000,"tokens":1000,"w":23,` +
		`"crowdexit2":{"name":"CROWDEXIT2","mode":"log","n":11,"below":5,"would_abort":true,"k":3,"parts":[8,0,3],"set":[]}}`,
	`{"ev":"presend_live_realized","kind":"rearm","mint":"MintW23","pnl":40000000,"t":1797300002100000000,"w":23}`,
	// T2 w24: passed, wins 0.06; T2 w25: passed, loses 0.05
	`{"alt":false,"ev":"presend_live_fill","mint":"MintW24","sig":"B1","slot":702,"sol_in":650000000,"spend":650000000,"t":1797300001400000000,"tokens":1000,"w":24,` +
		`"crowdexit2":{"name":"CROWDEXIT2","mode":"log","n":12,"below":1,"would_abort":false,"k":3,"parts":[8,0,4],"set":[]}}`,
	`{"ev":"presend_live_realized","mint":"MintW24","pnl":60000000,"t":1797300002200000000,"w":24}`,
	`{"alt":false,"ev":"presend_live_fill","mint":"MintW25","sig":"B3","slot":704,"sol_in":650000000,"spend":650000000,"t":1797300001500000000,"tokens":1000,"w":25,` +
		`"crowdexit2":{"name":"CROWDEXIT2","mode":"log","n":4,"below":0,"would_abort":false,"k":3,"parts":[2,0,2],"set":[]}}`,
	`{"ev":"presend_live_realized","mint":"MintW25","pnl":-50000000,"t":1797300002300000000,"w":25}`,
	// live with two thresholds: the check fails on the v0.4 program, the key again, the check passes (v0.5)
	`{"dip79":{"crowdexit2":"live","crowdexit2_k":4,"crowdexit2_k_a":3,"crowdexit2_n":16,"crowdexit2_recent":0,"guard_max_floors":16},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797300003000000000,` +
		`"was":{"dip79":{"crowdexit2":"log","crowdexit2_k":3,"crowdexit2_k_a":0,"crowdexit2_n":8,"crowdexit2_recent":4,"guard_max_floors":12}}}`,
	`{"err":"the guard program CYBERjpc REFUSES 16 floors with a group A in simulation: v0.4 takes 12 floors and one threshold","ev":"crowdexit2_live","max_floors":16,"name":"CROWDEXIT2","ok":false,"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","t":1797300003100000000}`,
	`{"dip79":{"crowdexit2_floor":0.85},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797300003200000000,"was":{"dip79":{"crowdexit2_floor":0.9}}}`,
	`{"ev":"crowdexit2_live","k":4,"k_a":3,"max_floors":16,"n":16,"n_a":8,"name":"CROWDEXIT2","ok":true,"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","t":1797300003300000000,"what":"snipe-guard CYBER.. answers our wallet"}`,
	`{"alt":true,"bytes":1215,"ev":"presend_attempt","mint":"MintW26","n":1,"path":"lane-a","sig":"C1","slot":800,"t":1797300004000000000,"w":26,` +
		`"crowdexit2":{"name":"CROWDEXIT2","n_floors":15,"max_viol":3,"set":16,"dropped":1,"cap":16,"group_a":{"n":8,"max_viol":2}}}`,
	`{"alt":false,"bytes":1231,"ev":"presend_attempt","mint":"MintW28","n":1,"path":"lane-a","sig":"C2","slot":801,"t":1797300004100000000,"w":28,` +
		`"crowdexit2":{"name":"CROWDEXIT2","n_floors":8,"max_viol":2,"set":16,"dropped":8,"cap":16}}`,
	`{"ack":200,"alt":true,"ev":"presend_attempt_land","fee":5000,"guard_abort":{"cnt":3,"kind":"floors_a"},"idx":90,"path":"lane-a","res":"guard_abort","send_slot":800,"sig":"C1","slot":800,"t":1797300004200000000,"w":26,` +
		`"crowdexit":{"name":"CROWDEXIT","mode":"log","guard":"crowdexit2","n":8,"below":3,"would_abort":true,"k":3,"set":[]},` +
		`"crowdexit2":{"name":"CROWDEXIT2","mode":"live","n":16,"below":3,"would_abort":true,"k":4,"n_a":8,"k_a":3,"below_a":3,"by":"a","carried":{"n_floors":15,"dropped":1},"set":[]}}`,
	`{"dip79":true,"err":"\"crowdexit2_recent\": 9 (an integer 0..8)","ev":"presend_live_ledger_mode","key":"crowdexit2_recent","ok":false,"path":"/x/ctl.json","t":1797300005000000000}`,
	`{"ev":"run_end","presend_live":{"dip79_crowdexit2":{"name":"CROWDEXIT2","mode":"live","want_live":true,"live":"live","held":false,"guard_max_floors":16,"fills":4,"fills_would_abort":2,"fills_carried":0,"lands":2,` +
		`"lands_would_abort":2,"tries":2,"guard_aborts":1,"verifies":2},"dip79_buy_alt":{"name":"BUY-ALT","state":"on","frozen":true,"tries_with":4,"tries_without_ab":4,"tries_without_ll":0}}}`,
}

func d79Text(t *testing.T, recs []string) (string, *D43Section, *D52Report, *Model) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d79")
	if sec == nil {
		t.Fatalf("no d79 section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R, M
}

func TestD79Records(t *testing.T) {
	txt, sec, R, M := d79Text(t, d79Recs)
	for _, w := range []string{
		"CROWDEXIT2 LIVE ON CHAIN · CROWDEXIT's own set, then the biggest holders of 0.3..3.0% up to 16 members · abort at 4 below OR 3 of the first 8 (group A: needs guard v0.5), floor 0.85 x the signing bag · floors a try carries at most (guard_max_floors) 16",
		"fills judged 4 (RA 1 T2 3): flagged (would_abort) 2 = 50% · of them wins 1 +0.0400, losses 1 -0.2500 · NET of the flagged -0.2100 (2 closed) · passed 2 realized +0.0100 (2) · set members avg 9.8",
		"landings judged 2 (ata_exists 1 guard_abort 1): would_abort 2 = 100%",
		"LIVE: tries with the wide guard 2, with floors 2, floors per try 11.5, tries with floors dropped (program cap / size) 2 · fills whose try carried it 0 · guard aborts 1 (floors_a 1) · guard checks passed 1, failed 1",
		"BUY TABLE (key \"buy_alt\"): BuyA1tTa.. ON · 11 addresses, 9 taken by index (245 bytes saved a try), 2 extra (a launch's buyback fee recipient) · FROZEN · engine's last state: on · A/B (key \"buy_alt_ab\") ON: windows with id mod 4 = 2, 3 WITH the table, the others without",
		"refused dip79 keys 1 (last crowdexit2_recent: \"crowdexit2_recent\": 9 (an integer 0..8))",
		"engine's run_end dip79_crowdexit2: ",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	// the A/B table: with the table 4 tries, 4 landed (3 same slot), median idx 120, 2 fills -0.21; without 4 tries, 2 landed + 1 unseen (1 same slot), 2 fills +0.01
	var with, without string
	for _, l := range sec.Lines {
		if strings.HasPrefix(l, "  WITH the table") {
			with = strings.Join(strings.Fields(l), " ")
		}
		if strings.HasPrefix(l, "  without the table") {
			without = strings.Join(strings.Fields(l), " ")
		}
	}
	if with != "WITH the table 4 4 0 75.0% 120 2 -0.2100" || without != "without the table 4 2 1 50.0% 400 2 +0.0100" {
		t.Errorf("the A/B rows:\n  %q\n  %q\n%s", with, without, txt)
	}
	if strings.Contains(txt, "HELD") {
		t.Errorf("the hold ended with \"live\":\n%s", txt)
	}
	// the JSON
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "live"`, `"live": "ON CHAIN"`, `"realized": -210000000`, `"k_a": "3"`, `"state": "on"`, `"same_slot": 3`, `"median_idx": 120`, `"fills_carried": 0`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	// THE FILTERS LOG ROW: the flagged fills scored on their real results
	row, ok := M.Filt.Report("", nil).Row("cx2")
	if !ok || row.Type != "LOG" || row.Name != "CROWDEXIT2 (log)" || row.Blocked != 2 || row.LoseN != 1 || row.WinN != 1 {
		t.Fatalf("the CROWDEXIT2 log row: %+v (ok %v)", row, ok)
	}
	// CONTROL STATE names every key; CROWDEXIT's own block is not told crowdexit2's hold / refusal
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`CROWDEXIT2 (key "crowdexit2"): LIVE`, `(key "crowdexit2_k_a"): 3`, `(key "crowdexit2_base"): CX`, `(key "guard_max_floors"): 16`, `(key "buy_alt"): ` + d79Table, `(key "buy_alt_ab"): ON`} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	if cx := d52Sec(R, "d68cx"); cx != nil {
		if c := strings.Join(cx.Lines, "\n"); strings.Contains(c, "HELD") || strings.Contains(c, "refused") {
			t.Errorf("CROWDEXIT's block took crowdexit2's hold / refusal:\n%s", c)
		}
	}
}

// the stages: held at the first read; the mixed set in log; the table reading / refused / switched off; verifying; refused by the program
func TestD79Stages(t *testing.T) {
	txt, _, _, _ := d79Text(t, d79Recs[:4])
	if !strings.Contains(txt, "CROWDEXIT2 LOG (live HELD at log") || !strings.Contains(txt, "CROWDEXIT's own set, then the biggest holders of 0.3..3.0% up to 8 members, then the 4 most recent buyers of 0.2..3.0% · abort at 3 below, floor 0.9") {
		t.Errorf("held + the mixed set:\n%s", txt)
	}
	if strings.Contains(txt, "BUY TABLE") {
		t.Errorf("no buy_alt key yet:\n%s", txt)
	}
	txt, _, _, _ = d79Text(t, d79Recs[:5])
	if !strings.Contains(txt, "BUY TABLE (key \"buy_alt\"): BuyA1tTa.. reading the table (the tries stay without it)") {
		t.Errorf("reading:\n%s", txt)
	}
	bad := append(append([]string(nil), d79Recs[:6]...),
		`{"err":"the table is DEACTIVATED (since slot 900): it stops resolving and can be closed","ev":"buy_alt_table","ok":false,"t":1797300000900000000,"table":"`+d79Table+`","was_on":true}`)
	txt, sec, _, _ := d79Text(t, bad)
	if !strings.Contains(txt, "REFUSED (the table is DEACTIVATED (since slot 900): it stops resolving and can be closed): SWITCHED OFF · the tries go without a table") {
		t.Errorf("switched off:\n%s", txt)
	}
	warn := false
	for _, tone := range sec.Tones {
		warn = warn || tone == "warn"
	}
	if !warn {
		t.Errorf("a refused table is a warning: %v", sec.Tones)
	}
	txt, _, _, _ = d79Text(t, d79Recs[:28])
	if !strings.Contains(txt, "CROWDEXIT2 LIVE verifying the guard") {
		t.Errorf("verifying:\n%s", txt)
	}
	txt, _, _, _ = d79Text(t, d79Recs[:29])
	if !strings.Contains(txt, "CROWDEXIT2 LIVE REFUSED (the guard program CYBERjpc REFUSES 16 floors with a group A in simulation: v0.4 takes 12 floors and one threshold): stays LOG") {
		t.Errorf("refused by the program:\n%s", txt)
	}
	txt, _, _, _ = d79Text(t, d79Recs[:30])
	if !strings.Contains(txt, "CROWDEXIT2 LIVE verifying the guard") {
		t.Errorf("a key changed after the failed check: verifying again:\n%s", txt)
	}
}

// TestD79Golden: the block's text and JSON, the FILTERS LOG row and the CONTROL STATE lines of the synthetic journal against
// testdata/golden79 (-update79 rewrites)
func TestD79Golden(t *testing.T) {
	_, sec, R, M := d79Text(t, d79Recs)
	row, _ := M.Filt.Report("", nil).Row("cx2")
	var ctl []string
	for _, l := range d52Sec(R, "control").Lines {
		if strings.Contains(l, "crowdexit2") || strings.Contains(l, "buy_alt") || strings.Contains(l, "guard_max_floors") {
			ctl = append(ctl, l)
		}
	}
	rowTxt := "FILTERS LOG row: " + row.Name + " | type " + row.Type + " | flagged " + Itoa(int64(row.Blocked)) + " | wins " + Itoa(int64(row.WinN)) + " | losses " + Itoa(int64(row.LoseN)) + " | note: " + row.Note
	for _, g := range []struct{ name, got string }{
		{"d79_block.txt", sec.Title + "\n" + strings.Join(sec.Lines, "\n") + "\n"},
		{"d79_block.json", JSONDumps(sec.JSON) + "\n"},
		{"d79_filter_row_and_control.txt", rowTxt + "\n" + strings.Join(ctl, "\n") + "\n"},
	} {
		fp := filepath.Join("testdata", "golden79", g.name)
		if *update79 {
			os.MkdirAll(filepath.Dir(fp), 0o755)
			if err := os.WriteFile(fp, []byte(g.got), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(fp)
		if err != nil {
			t.Errorf("%s: no golden (run with -update79)", g.name)
			continue
		}
		if string(want) != g.got {
			t.Errorf("%s differs from the golden:\n%s", g.name, firstDiffLine(string(want), g.got))
		}
	}
}

// no dip79 field / record / key: no block, no row, CONTROL without a dip79 key (every older journal; the other blocks' test journals)
func TestD79Absent(t *testing.T) {
	for _, recs := range [][]string{d62lRecs, d65Recs, d67Recs, d68Recs, d68cxRecs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		R := M.D52.Report(v, M)
		if d52Sec(R, "d79") != nil {
			t.Fatalf("a d79 section without its records")
		}
		if _, ok := M.Filt.Report("", nil).Row("cx2"); ok {
			t.Fatalf("a CROWDEXIT2 row without its field")
		}
		if c := d52Sec(R, "control"); c != nil {
			if js := JSONDumps(c.JSON); strings.Contains(js, "crowdexit2") || strings.Contains(js, "buy_alt") || strings.Contains(js, "guard_max_floors") {
				t.Fatalf("CONTROL with a dip79 key: %s", js)
			}
		}
	}
}
