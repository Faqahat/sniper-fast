package core

import (
	"flag"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

var update82 = flag.Bool("update82", false, "rewrite the dip82 golden block (testdata/golden82)")

// dip82: synthetic records in the engine's own formats (ps82_kestrel.rs / kesctl.rs and their tests): "probe" at the first read HELD at
// log; log + the load (gap 12 min); four scored creates (three picks: one would-buy with known legs, one legs_unknown, one no-pick);
// the paper; the state; probe: a pick bought, a revert (6042), the fill 2 trades behind the create, the exit, the realized result; a
// refused key; the stop (loss_cap); run_end.
var d82Recs = []string{
	`{"ev":"run_start","t":1797500000000000000}`,
	`{"dip82":true,"err":"held (start)","ev":"presend_live_ledger_mode","kept":"log","key":"kestrel","ok":false,"path":"/x/ctl.json","t":1797500000100000000}`,
	`{"dip82":{"kestrel":{"kestrel":"log"}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","state":{"kestrel":"log","kestrel_size_sol":0.25},"t":1797500000200000000,"was":{"dip82":{"kestrel":{"kestrel":"off"}}}}`,
	`{"ev":"kestrel_load","ok":true,"err":null,"model":"/root/dip/kestrel_model_B_EVh_1217.txt","model_sha256":"28a2377fa07e08943d361fee8c03eef082d09ef61071892281723764d80a8775","state":"/root/dip/kestrel_state.kst","state_bytes":242625617,"secs":4.2,"gap_min":12.0,"max_age_min":30,"probe_live_ok":true,"t":1797500000300000000}`,
	`{"ev":"kestrel_score","mint":"MintA","slot":1000,"src":"shred","pick":true,"score":0.8,"thr":0.0,"decision":"would_buy","legs_known":true,"legs":{"at_score":"known"},"decision_us":180,"mode":"log","t":1797500001000000000}`,
	`{"ev":"kestrel_score","mint":"MintB","slot":1001,"src":"shred","pick":true,"score":0.2,"thr":0.0,"decision":"legs_unknown","legs_known":false,"legs":{"at_score":"bundle_open"},"decision_us":150,"mode":"log","t":1797500001100000000}`,
	`{"ev":"kestrel_score","mint":"MintC","slot":1002,"src":"shred","pick":false,"score":-1.5,"thr":0.0,"decision":"no_pick","legs_known":null,"decision_us":120,"mode":"log","t":1797500001200000000}`,
	`{"ev":"kestrel_score","mint":"MintD","slot":1003,"src":"exec","pick":true,"score":0.1,"thr":0.0,"decision":"exec_source","legs_known":null,"decision_us":900000,"mode":"log","t":1797500001300000000}`,
	`{"ev":"kestrel_paper","mint":"MintA","create_slot":1000,"decision":"would_buy","size":0.25,"tokens":8000000000000,"exit_slots":3,"end_slot":1003,"end_vsol":33.0,"value":0.012,"t":1797500002000000000}`,
	`{"ev":"kestrel_paper","mint":"MintB","create_slot":1001,"decision":"legs_unknown","size":0.25,"tokens":7000000000000,"exit_slots":3,"end_slot":1004,"end_vsol":31.0,"value":-0.004,"t":1797500002100000000}`,
	`{"ev":"kestrel_create_exec","mint":"MintA","slot":1000,"idx":40,"ok":true,"dev_exact":true,"t":1797500002200000000}`,
	`{"ev":"kestrel_state","mode":"log","creates":{"scored":4,"picks":3,"scored_per_h":640,"picks_per_h":38.5,"not_scored":{"mayhem":2,"non_sol":1}},"decision_us":{"p50":160,"p99":900},"budgets_left":{"fills":100,"loss":0.5,"revert_fee":0.3,"hours":12,"pnl_stop_after":60},"keys":{"kestrel":"log","kestrel_size_sol":0.25},"t":1797500003000000000}`,
	// probe
	`{"dip82":{"kestrel":{"kestrel":"probe"}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797500004000000000,"was":{"dip82":{"kestrel":{"kestrel":"log"}}}}`,
	`{"ev":"kestrel_score","mint":"MintE","slot":1100,"src":"shred","pick":true,"score":1.1,"thr":0.0,"decision":"buy","w":81,"legs_known":true,"legs":{"at_score":"known"},"decision_us":170,"mode":"probe","t":1797500005000000000}`,
	`{"ev":"presend_attempt","w":81,"kind":"kestrel","mint":"MintE","slot":1100,"path":"flashblock-ps","t":1797500005000100000}`,
	`{"ev":"kestrel_try","w":81,"mint":"MintE","lane":"flashblock-ps","create_slot":1100,"send_slot":1100,"deadline":1101,"land_slot":1100,"index":30,"trades_behind":5,"res":"6042","revert_reason":"6042","fee":105000,"t":1797500005100000000}`,
	`{"ev":"kestrel_try","w":81,"mint":"MintE","lane":"speedlanding-ps","create_slot":1100,"send_slot":1100,"deadline":1101,"land_slot":1101,"index":4,"trades_behind":2,"res":"ok","revert_reason":null,"fee":105000,"t":1797500005200000000}`,
	`{"ev":"kestrel_fill","w":81,"mint":"MintE","create_slot":1100,"slot":1101,"index":4,"size":0.25,"tokens":8000000000000,"trades_behind":2,"lane":"speedlanding-ps","t":1797500005200000001}`,
	`{"ev":"kestrel_exit","w":81,"mint":"MintE","sold":true,"sell_slot":1104,"t":1797500005500000000}`,
	`{"ev":"kestrel_realized","w":81,"mint":"MintE","realized":-0.021,"total":-0.021,"n":1,"t":1797500005600000000}`,
	`{"dip82":true,"err":"\"kestrel_tries\": 9 (an integer 1..4)","ev":"presend_live_ledger_mode","key":"kestrel_tries","ok":false,"path":"/x/ctl.json","t":1797500006000000000}`,
	`{"ev":"kestrel_stop","why":"loss_cap","what":"realized -0.500000 SOL <= -0.500000","mode_was":"probe","fills":1,"t":1797500007000000000}`,
	`{"by":"stop","dip82":{"kestrel":{"kestrel":"log"}},"ev":"presend_live_ledger_mode","ok":true,"path":"stop","stop":"loss_cap","t":1797500007000000001,"was":{"dip82":{"kestrel":{"kestrel":"probe"}}}}`,
	`{"dip82":true,"err":"held (loss_cap)","ev":"presend_live_ledger_mode","kept":"log","key":"kestrel","ok":false,"path":"/x/ctl.json","t":1797500007100000000}`,
	`{"dip82_kestrel":{"mode":"log","creates":{"scored":5,"picks":4,"scored_per_h":600,"picks_per_h":40.0},"decision_us":{"p50":165,"p99":880},"budgets_left":{"fills":99,"loss":0.479,"revert_fee":0.299895,"hours":11.5,"pnl_stop_after":59},"keys":{"kestrel":"log","kestrel_size_sol":0.25}},"ev":"run_end"}`,
}

func d82Text(t *testing.T, recs []string) (string, *D43Section, *D52Report) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d82")
	if sec == nil {
		t.Fatalf("no d82 section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R
}

func TestD82Records(t *testing.T) {
	txt, sec, R := d82Text(t, d82Recs)
	for _, w := range []string{
		"KESTREL LOG (HELD at log: loss_cap; write \"log\", then the mode) · STOPPED ITSELF: loss_cap (realized -0.500000 SOL <= -0.500000) · state loaded, gap 12.0 min (max 30) · model 28a2377f",
		"creates scored 5 (600/h) · picks 4 (40.0/h, thr 0) · LEGS KNOWN 2 of 3 = 67% (rule skip, wait 2000 us) · decision us p50 165 p99 880 · not scored: mayhem 2 non_sol 1",
		"decisions: buy 1 exec_source 1 legs_unknown 1 no_pick 1 would_buy 1",
		"tries resolved 2 · landed 2 100% · unseen 0 · REVERTS 1 (fees 0.000105 SOL)",
		"results: 6042 1 ok 1 · lanes: flashblock-ps 1 speedlanding-ps 1",
		"fills 1 (trades behind the create: median 2.0) · closed 1 · realized -0.0210 SOL over 1, wins 0 · exit +3 slots · paper SOL by decision: legs_unknown -0.0040 (1), would_buy 0.0120 (1)",
		"budgets left: fills 99 of 100 · loss 0.4790 of 0.5 SOL · revert fees 0.2999 of 0.3 SOL · 11.50 of 12 h · P&L stop after 59 more closed fills · open <= 2",
		"first-shred check at the executed create: 1 creates, dev buy inexact 0",
		"refused dip82 keys 1 (last kestrel_tries:",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "log"`, `"held": "loss_cap"`, `"loaded": true`, `"picks": 4`, `"legs_known": 2`, `"reverts": 1`, `"revert_fees": 105000`, `"fills": 1`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `(key "kestrel"): LOG`) {
		t.Errorf("CONTROL lacks the kestrel keys:\n%s", ctl)
	}
	if laneKind("kestrel") != "KESTREL" {
		t.Errorf("a KESTREL fill in the older tables: %s", laneKind("kestrel"))
	}
}

// the stages: held at the first read; log after the hold was lifted; a load failure; an old state
func TestD82Stages(t *testing.T) {
	txt, _, _ := d82Text(t, d82Recs[:2])
	if !strings.HasPrefix(txt, "KESTREL OFF (HELD at log: start; write \"log\", then the mode)") {
		t.Errorf("held:\n%s", txt)
	}
	txt, _, _ = d82Text(t, d82Recs[:3])
	if !strings.HasPrefix(txt, "KESTREL LOG · state loading") {
		t.Errorf("log, loading:\n%s", txt)
	}
	fail := append(append([]string{}, d82Recs[:3]...), `{"ev":"kestrel_load","ok":false,"err":"m.txt: sha256 00ff is not the frozen KESTREL-Lite model","gap_min":null,"probe_live_ok":false,"t":1797500000300000000}`)
	txt, sec, _ := d82Text(t, fail)
	if !strings.Contains(txt, "LOAD FAILED: m.txt: sha256 00ff is not the frozen KESTREL-Lite model") || sec.Tones[0] != "warn" {
		t.Errorf("load failed:\n%s", txt)
	}
	old := append(append([]string{}, d82Recs[:3]...), `{"ev":"kestrel_load","ok":true,"model_sha256":"28a2377fa07e","gap_min":45.5,"probe_live_ok":false,"t":1797500000300000000}`)
	txt, sec, _ = d82Text(t, old)
	if !strings.Contains(txt, "state loaded, gap 45.5 min (max 30): probe / live REFUSED (rebuild the state)") || sec.Tones[0] != "warn" {
		t.Errorf("old state:\n%s", txt)
	}
}

func TestD82Golden(t *testing.T) {
	_, sec, R := d82Text(t, d82Recs)
	var ctl []string
	for _, l := range d52Sec(R, "control").Lines {
		if strings.Contains(l, "kestrel") {
			ctl = append(ctl, l)
		}
	}
	for _, g := range []struct{ name, got string }{
		{"d82_block.txt", sec.Title + "\n" + strings.Join(sec.Lines, "\n") + "\n"},
		{"d82_block.json", JSONDumps(sec.JSON) + "\n"},
		{"d82_control.txt", strings.Join(ctl, "\n") + "\n"},
	} {
		fp := filepath.Join("testdata", "golden82", g.name)
		if *update82 {
			os.MkdirAll(filepath.Dir(fp), 0o755)
			if err := os.WriteFile(fp, []byte(g.got), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(fp)
		if err != nil {
			t.Errorf("%s: no golden (run with -update82)", g.name)
			continue
		}
		if string(want) != g.got {
			t.Errorf("%s differs from the golden:\n%s", g.name, firstDiffLine(string(want), g.got))
		}
	}
}

// no kestrel record / key: no block, CONTROL without a kestrel key (every older journal, the dip81 one included)
func TestD82Absent(t *testing.T) {
	for _, recs := range [][]string{d62lRecs, d65Recs, d67Recs, d68Recs, d68cxRecs, d79Recs, d80Recs, d81Recs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		R := M.D52.Report(v, M)
		if d52Sec(R, "d82") != nil {
			t.Fatalf("a d82 section without its records")
		}
		if c := d52Sec(R, "control"); c != nil {
			if js := JSONDumps(c.JSON); strings.Contains(js, "kestrel") {
				t.Fatalf("CONTROL with a kestrel key: %s", js)
			}
		}
	}
}
