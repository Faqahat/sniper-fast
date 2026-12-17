package core

import (
	"flag"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

var update81 = flag.Bool("update81", false, "rewrite the dip81 golden block (testdata/golden81)")

// dip81: synthetic records in the engine's own formats (ps81_lc1.rs / lc1ctl.rs and their tests): "catch" at the first read HELD at log;
// log; the lists; two creates (one armed); catch: three tries around a leader's buy (before / after on target / unseen) + one early and
// one late; the leader events (caught at seat 2, all before, not armed); the state; probe: a failed try, a fill at seat 1, a leader-exit
// note, the exit; rate drops; the on-target warning; a refused key; the stop; run_end.
var d81Recs = []string{
	`{"ev":"run_start","t":1797500000000000000}`,
	`{"dip81":true,"err":"held (start)","ev":"presend_live_ledger_mode","kept":"log","key":"lc1","ok":false,"path":"/x/ctl.json","t":1797500000100000000}`,
	`{"dip81":{"lc1":{"lc1":"log"}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","state":{"lc1":"log","lc1_k":3},"t":1797500000200000000,"was":{"dip81":{"lc1":{"lc1":"off"}}}}`,
	`{"ev":"lc1_lists","n":35,"ok":true,"path":"/root/dip/lc1_hosts.json","t":1797500000300000000,"what":"hosts"}`,
	`{"ev":"lc1_lists","n":40,"ok":true,"path":"/root/dip/lc1_leaders_seat40.json","t":1797500000300000001,"what":"leaders"}`,
	`{"dip81":{"lc1":{"lc1_leaders":"/root/dip/lc1_leaders_seat40.json"}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797500000400000000,"was":{"dip81":{"lc1":{"lc1_leaders":"/root/dip/lc1_leaders.json"}}}}`,
	`{"dip81":{"lc1":{"lc1":"catch"}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797500000500000000,"was":{"dip81":{"lc1":{"lc1":"log"}}}}`,
	`{"armed":true,"create_slot":1000,"creator":"Cre8","dev_sol":2.5,"ev":"lc1_arm","host":"meta.uxento.io","idx":4,"mayhem":false,"mint":"MintA","mode":"catch","reason_if_not":null,"t":1797500001000000000,"w":4398046511105,"win":[1003,1080]}`,
	`{"armed":false,"create_slot":1000,"creator":"Cre9","dev_sol":0.5,"ev":"lc1_arm","host":"ipfs.io","idx":9,"mayhem":false,"mint":"MintB","mode":"catch","reason_if_not":"dev_sol","t":1797500001000000001}`,
	// slot 1010: the leader buys at index 10; our tries land at 5 (before), 14 (after: the seat = 2 trades behind), one is never seen
	`{"catch":true,"cu_price":0,"err":"ix0:custom:0x1","ev":"lc1_try","fee":5000,"index":5,"land_slot":1010,"lane":"flashblock-ps","leader_client":"JitoLabs","mint":"MintA","n_leaders":40,"on_target":true,"res":"g1_no_holder","send_off_ms":-80.2,"send_slot":1009,"sig":"S1","t":1797500002000000000,"target_slot":1010,"tip":100000,"w":4398046511105}`,
	`{"catch":true,"cu_price":0,"err":"ix0:custom:0x1","ev":"lc1_try","fee":5000,"index":14,"land_slot":1010,"lane":"speedlanding-ps","leader_client":"JitoLabs","mint":"MintA","n_leaders":40,"on_target":true,"res":"g1_no_holder","send_off_ms":-8.4,"send_slot":1009,"sig":"S2","t":1797500002000000001,"target_slot":1010,"tip":1000000,"w":4398046511105}`,
	`{"catch":true,"cu_price":0,"err":null,"ev":"lc1_try","fee":0,"index":null,"land_slot":null,"lane":"astralane-ps","leader_client":"JitoLabs","mint":"MintA","n_leaders":40,"on_target":null,"res":"unseen","send_off_ms":63.3,"send_slot":1010,"sig":"S3","t":1797500002000000002,"target_slot":1010,"tip":100000,"w":4398046511105}`,
	// an early landing (target 1012, landed 1011) and a late one (target 1012, landed 1013: the guard's slot check)
	`{"catch":true,"cu_price":0,"err":"ix0:custom:0x1","ev":"lc1_try","fee":5000,"index":3,"land_slot":1011,"lane":"flashblock-ps","leader_client":"JitoLabs","mint":"MintA","n_leaders":39,"on_target":false,"res":"g1_no_holder","send_off_ms":-80.0,"send_slot":1011,"sig":"S4","t":1797500002100000000,"target_slot":1012,"tip":100000,"w":4398046511105}`,
	`{"catch":true,"cu_price":0,"err":"ix0:custom:0x2","ev":"lc1_try","fee":5000,"index":2,"land_slot":1013,"lane":"flashblock-ps","leader_client":"JitoLabs","mint":"MintA","n_leaders":39,"on_target":false,"res":"g1_no_holder","send_off_ms":63.0,"send_slot":1012,"sig":"S5","t":1797500002200000000,"target_slot":1012,"tip":100000,"w":4398046511105}`,
	`{"armed":true,"catch":{"caught":1,"n":1},"caught":true,"ev":"lc1_event","filled":false,"first_try_after":{"index":14,"lane":"speedlanding-ps","res":"g1_no_holder","sig":"S2"},"held":false,"index":10,"lag_slots":0,"leader":"LeadA","mint":"MintA","miss_reason":null,"mode":"catch","paper":{"exit_slots":2,"seat":0,"size":0.49,"value":0.0412},"slot":1010,"sol":0.5,"t":1797500003000000000,"trades_behind":2,"tries_after":1,"tries_before":1,"tries_in_slot":3,"tries_landed":2,"vsol":33.0,"w":4398046511105,"would_carry":40}`,
	`{"armed":true,"catch":{"caught":1,"n":2},"caught":false,"ev":"lc1_event","filled":false,"first_try_after":null,"held":false,"index":9,"lag_slots":0,"leader":"LeadB","mint":"MintA","miss_reason":"all_before","mode":"catch","paper":{"exit_slots":2,"seat":0,"size":0.49,"value":-0.0101},"slot":1011,"sol":0.6,"t":1797500003000000001,"trades_behind":null,"tries_after":0,"tries_before":1,"tries_in_slot":3,"tries_landed":1,"vsol":33.6,"w":4398046511105,"would_carry":39}`,
	`{"armed":false,"catch":{"caught":1,"n":2},"caught":false,"ev":"lc1_event","filled":false,"first_try_after":null,"held":false,"index":3,"lag_slots":1,"leader":"LeadA","mint":"MintZ","miss_reason":"not_armed","mode":"catch","paper":null,"slot":1012,"sol":1.0,"t":1797500003000000002,"trades_behind":null,"tries_after":0,"tries_before":0,"tries_in_slot":0,"tries_landed":0,"vsol":40.0,"w":null,"would_carry":0}`,
	`{"armed":1,"arms":1,"behind_hist":[0,0,1,0,0],"budgets_left":{"catch_fee":0.84998,"catch_hours":5.9,"fail_fee":2.6,"fills":60,"hours":12.0,"loss":1.0},"catch_rate":0.5,"caught":1,"creates":2,"ev":"lc1_state","events":3,"events_armed":2,"hosts":35,"keys":{"lc1":"catch","lc1_catch_fee_budget_sol":0.85,"lc1_k":3,"lc1_lead_ms":80,"lc1_max_fills":60},"lanes_seen":["flashblock-ps","speedlanding-ps"],"leaders":40,"mode":"catch","not_sent":{"lc1_no_atas":2,"lc1_vsol":7},"t":1797500004000000000,"windows":{"catch":1,"live":0}}`,
	// probe: a failed buying try (its fee is a presend_attempt_land's: every arm's path), a fill one trade behind the leader, the leader sells, the exit
	`{"dip81":{"lc1":{"lc1":"probe"}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797500005000000000,"was":{"dip81":{"lc1":{"lc1":"catch"}}}}`,
	`{"catch":false,"cu_price":0,"err":"ix3:custom:0x179a","ev":"lc1_try","fee":5000,"index":22,"land_slot":1100,"lane":"flashblock-ps","leader_client":"AgaveBam","mint":"MintC","n_leaders":40,"on_target":true,"res":"6042","send_off_ms":-79.6,"send_slot":1099,"sig":"S6","t":1797500006000000000,"target_slot":1100,"tip":100000,"w":77}`,
	`{"catch":false,"cu_price":0,"err":null,"ev":"lc1_try","fee":5000,"index":13,"land_slot":1104,"lane":"speedlanding-ps","leader_client":"JitoLabs","mint":"MintC","n_leaders":40,"on_target":true,"res":"ok","send_off_ms":-8.0,"send_slot":1103,"sig":"S7","t":1797500006100000000,"target_slot":1104,"tip":1000000,"w":77}`,
	`{"ev":"lc1_fill","fee":5000,"index":13,"lane":"speedlanding-ps","leader":"LeadA","mint":"MintC","sig":"S7","size":0.49,"slot":1104,"t":1797500006100000001,"tip":1000000,"tokens":13000000000000,"trades_behind":1,"w":77}`,
	`{"armed":true,"catch":{"caught":2,"n":3},"caught":true,"ev":"lc1_event","filled":true,"first_try_after":{"index":13,"lane":"speedlanding-ps","res":"ok","sig":"S7"},"held":false,"index":10,"lag_slots":0,"leader":"LeadA","mint":"MintC","miss_reason":null,"mode":"probe","paper":{"exit_slots":2,"seat":0,"size":0.49,"value":0.03},"slot":1104,"sol":0.8,"t":1797500006200000000,"trades_behind":1,"tries_after":1,"tries_before":0,"tries_in_slot":3,"tries_landed":1,"vsol":36.0,"w":77,"would_carry":40}`,
	`{"did":"would_sell","ev":"lc1_leader_exit","index":5,"leader":"LeadA","leader_sol":250000000,"mint":"MintC","mode":"log","slot":1105,"t":1797500006300000000,"value_now":480000000,"vsol":35000000000,"w":77}`,
	`{"ev":"lc1_exit","index":13,"leader":"LeadA","leader_exit":"log","mint":"MintC","realized":0.035,"sell_sig":"X1","sell_slot":1106,"sig":"S7","size":0.49,"slot":1104,"t":1797500006400000000,"tokens":13000000000000,"trades_behind":1,"w":77}`,
	`{"by":{"lc1_rate":12,"lc1_reserve_lane":3},"cap_per_s":20,"ev":"lc1_rate_drop","n":15,"t":1797500006500000000,"total":15}`,
	`{"ev":"lc1_warn","lanes":{},"lead_ms":80,"min":0.6,"n":500,"share":0.41,"t":1797500006600000000,"what":"on_target"}`,
	`{"dip81":true,"err":"\"lc1_k\": 9 (an integer 1..6)","ev":"presend_live_ledger_mode","key":"lc1_k","ok":false,"path":"/x/ctl.json","t":1797500006700000000}`,
	`{"caught":2,"ev":"lc1_stop","events":3,"fees_catch":20000,"fees_failed":5000,"fills":1,"limits":{},"mode_was":"probe","realized":35000000,"t":1797500007000000000,"what":"1 fills >= 1","why":"max_fills"}`,
	`{"by":"stop","dip81":{"lc1":{"lc1":"log"}},"ev":"presend_live_ledger_mode","ok":true,"path":"stop","stop":"max_fills","t":1797500007000000001,"was":{"dip81":{"lc1":{"lc1":"probe"}}}}`,
	`{"dip81":true,"err":"held (max_fills)","ev":"presend_live_ledger_mode","kept":"log","key":"lc1","ok":false,"path":"/x/ctl.json","t":1797500007100000000}`,
	`{"dip81_lc1":{"armed":0,"budgets_left":{"catch_fee":0.84998,"catch_hours":5.5,"fail_fee":2.599995,"fills":0,"hours":11.9,"loss":1.0},"hosts":35,"keys":{"lc1":"log","lc1_k":3,"lc1_lead_ms":80,"lc1_max_fills":1},"lanes_seen":["flashblock-ps","speedlanding-ps"],"leaders":40,"mode":"log","not_sent":{"lc1_vsol":9},"windows":{"catch":0,"live":0}},"ev":"run_end"}`,
}

func d81Text(t *testing.T, recs []string) (string, *D43Section, *D52Report, *Model) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d81")
	if sec == nil {
		t.Fatalf("no d81 section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R, M
}

func TestD81Records(t *testing.T) {
	txt, sec, R, M := d81Text(t, d81Recs)
	for _, w := range []string{
		"LC1 LOG (HELD at log: max_fills; write \"log\", then the mode) · STOPPED ITSELF: max_fills (1 fills >= 1) · armed now 0 (windows catch 0, live 0) · armed 1 of 2 creates (not armed: dev_sol 1) · lists: hosts 35, leaders 40",
		"WARNING: only 41% of the last 500 landed tries landed in their TARGET slot (< 60%; said 1x): the lead lc1_lead_ms 80 does not fit the lanes now",
		"tries resolved 7 (catch 5, buying 2) · landed 6 86% · unseen 1 · ON TARGET 4 67%, early 1 17%, late 1 17% · rate drops 15 · 3 tries / target slot, lead 80 ms, stagger even, <= 20/s, CU price 0",
		"results: 6042 1 g1_no_holder 4 ok 1 unseen 1",
		"lanes the engine SAW a catch try land on (probe / live use only these): flashblock-ps, speedlanding-ps",
		"leader events 4 · armed + sending 3 · CAUGHT 2 = 67% (stop under 0.6 after 50 in probe / live) · tries landed before / after the leader in his slot 2 / 2 · missed: all_before 1 not_armed 1",
		"SEAT (trades behind the leader of our first try after him) 0: 0 · 1: 1 · 2: 1 · 3: 0 · 4+: 0 · seat 0-1 1 of 2 = 50% (go / no-go: >= 35% with catch >= 80%) · paper at seat 0 0.0611 SOL over 3 events",
		"fills 1 (seat 0/1/2/3/4+ 0/1/0/0/0) · closed 1, wins 1 · realized 0.0350 SOL · failed-try fees 0.000005 SOL · catch fees 0.000020 SOL · size 0.49 SOL, exit +2 slots · leader exit log (would 1, sold 0)",
		"budgets left: catch fees 0.8500 of 0.85 SOL, 5.50 of 6 h · fills 0 of 1 · loss 1.0000 of 1 SOL · failed-try fees 2.6000 of 2.6 SOL · 11.90 of 12 h",
		"due tries not sent (the engine's counts): lc1_vsol 9",
		"refused dip81 keys 1 (last lc1_k:",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	rows := map[string]string{}
	for _, l := range sec.Lines {
		f := strings.Join(strings.Fields(l), " ")
		for _, c := range []string{"flashblock-ps", "speedlanding-ps", "astralane-ps"} {
			if strings.HasPrefix(f, c) {
				rows[c] = f
			}
		}
	}
	if rows["flashblock-ps"] != "flashblock-ps 4 4 0 2 50% 1 25% 1 25%" || rows["speedlanding-ps"] != "speedlanding-ps 2 2 0 2 100% 0 0% 0 0%" || rows["astralane-ps"] != "astralane-ps 1 0 1 0 - 0 - 0 -" {
		t.Errorf("the lane rows: %q\n%s", rows, txt)
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "log"`, `"held": "max_fills"`, `"tries": 7`, `"on_target": 4`, `"early": 1`, `"late": 1`, `"caught": 2`, `"events_armed": 3`, `"seat_known": 2`, `"fills": 1`, `"fees_catch": 20000`,
		`"fees_failed": 5000`, `"rate_drops": 15`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `(key "lc1"): LOG`) || !strings.Contains(ctl, "lc1_leaders") {
		t.Errorf("CONTROL lacks the lc1 keys:\n%s", ctl)
	}
	// THE CATCH TRIES' FEES ARE IN THE RUN'S FAILED-TRY FEES (RUN P&L): 4 landed catch tries x 5,000; the failed buying try's fee is not
	// counted from its lc1_try (the engine writes its presend_attempt_land as every arm's)
	S := M.jcur()
	if S.PSFeeCnt != 20000 || S.PSFeeN != 4 || S.kindRec("lc1").Fees != 20000 || S.PSNet() != -20000 {
		t.Errorf("the catch fees in the run's fees: counted %d over %d, the lc1 row %d, net %d", S.PSFeeCnt, S.PSFeeN, S.kindRec("lc1").Fees, S.PSNet())
	}
	if laneKind("lc1") != "LC1" {
		t.Errorf("an LC1 fill in the older tables: %s", laneKind("lc1"))
	}
}

// the stages: held at the first read; catch running (no stop, no warning); the seat line in catch mode
func TestD81Stages(t *testing.T) {
	txt, _, _, _ := d81Text(t, d81Recs[:3])
	if !strings.HasPrefix(txt, "LC1 LOG · armed now 0") || strings.Contains(txt, "STOPPED") {
		t.Errorf("log after the hold was lifted:\n%s", txt)
	}
	txt, _, _, _ = d81Text(t, d81Recs[:2])
	if !strings.HasPrefix(txt, "LC1 OFF (HELD at log: start; write \"log\", then the mode)") {
		t.Errorf("held:\n%s", txt)
	}
	txt, _, _, _ = d81Text(t, d81Recs[:18])
	for _, w := range []string{"LC1 CATCH · armed now 1 (windows catch 1, live 0)", "CAUGHT 1 = 50%", "0: 0 · 1: 0 · 2: 1 · 3: 0 · 4+: 0 · seat 0-1 0 of 1 = 0%", "catch fees 0.000020 SOL", "budgets left: catch fees 0.8500 of 0.85 SOL, 5.90 of 6 h"} {
		if !strings.Contains(txt, w) {
			t.Errorf("catch: lacks %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "STOPPED") || strings.Contains(txt, "WARNING") || strings.Contains(txt, "HELD") {
		t.Errorf("catch: no stop / warning / hold yet:\n%s", txt)
	}
}

func TestD81Golden(t *testing.T) {
	_, sec, R, _ := d81Text(t, d81Recs)
	var ctl []string
	for _, l := range d52Sec(R, "control").Lines {
		if strings.Contains(l, "lc1") {
			ctl = append(ctl, l)
		}
	}
	for _, g := range []struct{ name, got string }{
		{"d81_block.txt", sec.Title + "\n" + strings.Join(sec.Lines, "\n") + "\n"},
		{"d81_block.json", JSONDumps(sec.JSON) + "\n"},
		{"d81_control.txt", strings.Join(ctl, "\n") + "\n"},
	} {
		fp := filepath.Join("testdata", "golden81", g.name)
		if *update81 {
			os.MkdirAll(filepath.Dir(fp), 0o755)
			if err := os.WriteFile(fp, []byte(g.got), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(fp)
		if err != nil {
			t.Errorf("%s: no golden (run with -update81)", g.name)
			continue
		}
		if string(want) != g.got {
			t.Errorf("%s differs from the golden:\n%s", g.name, firstDiffLine(string(want), g.got))
		}
	}
}

// no lc1 record / key: no block, CONTROL without an lc1 key, the fees untouched (every older journal)
func TestD81Absent(t *testing.T) {
	for _, recs := range [][]string{d62lRecs, d65Recs, d67Recs, d68Recs, d68cxRecs, d79Recs, d80Recs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		R := M.D52.Report(v, M)
		if d52Sec(R, "d81") != nil {
			t.Fatalf("a d81 section without its records")
		}
		if c := d52Sec(R, "control"); c != nil {
			if js := JSONDumps(c.JSON); strings.Contains(js, "lc1") {
				t.Fatalf("CONTROL with an lc1 key: %s", js)
			}
		}
	}
}
