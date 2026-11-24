package core

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip62: the WF1 LIVE block. testdata/dip62/sample_wf1_live_records.ndjson = the records of the engine's own test
// `dip62_tries_fill_exit_and_catch_rate` (DIP62_DUMP): the interlock with a guard program, one live window, three tries (two fail at
// the guard with error 1, the third fills behind the trigger of rank 7), the paper's 2-slot exit, the catch record of that trigger
// (in the band at +15 and +30, covered, carried, filled), the run_end totals.

func d62Lines(t *testing.T) [][]byte {
	b, err := os.ReadFile(filepath.Join("testdata", "dip62", "sample_wf1_live_records.ndjson"))
	if err != nil {
		t.Fatal(err)
	}
	return bytes.Split(bytes.TrimSpace(b), []byte("\n"))
}

func TestD62WF1Live(t *testing.T) {
	lines := d62Lines(t)
	M := NewModel(0, 100)
	M.FeedJSONL(lines)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	D := M.D52
	w := D.wf1l
	if w == nil || !w.hasStart || w.format != "v1" || w.perTry != 40 || w.size != 1e9 || w.k != 3 || w.arms != 1 {
		t.Fatalf("wf1 live %+v", w)
	}
	if w.trig != 1 || w.in15 != 1 || w.in30 != 1 || w.cov30 != 1 || w.carried30 != 1 || w.fill30 != 1 || w.fill15 != 1 || w.fillOut != 0 {
		t.Fatalf("catch counts %+v", w)
	}
	if w.breakEven < 0.20 || w.breakEven > 0.23 || w.failFee < 5000 || w.failFee > 5200 {
		t.Fatalf("break-even %v fail fee %v", w.breakEven, w.failFee)
	}
	v, _ := d52View(M)
	R := D.Report(v, M)
	var sec *D43Section
	for _, x := range R.Sections {
		if x.Key == "wf1_live" {
			sec = x
		}
	}
	if sec == nil {
		t.Fatalf("no WF1 LIVE section: %v", R.Sections)
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, want := range []string{"REAL MONEY", "mode LIVE", "format v1 (40 watched wallets per try)", "guard program GuardWF1", "3 tries per armed token-slot (3 rank blocks, active-first try ON; list 80, not carried 0)", "live windows armed 1",
		"CATCH RATE at +30: filled 1 of 1 in-band triggers = 100.0%", "break-even 22% [PAPER]", "go-on line 32%", "1 of 300 triggers for the verdict", "our window was armed in the slot 1", "the wallet was in a try we sent 1",
		"at +15: filled 1 of 1", "g1_no_holder 2", "ok 1", "engine's run_end: tries sent 3", "fills 1", "gate: not enough triggers"} {
		if !strings.Contains(txt, want) {
			t.Errorf("WF1 LIVE block lacks %q:\n%s", want, txt)
		}
	}
	// the WF1 LOG block of the same run is still there (the paper keeps running in every mode)
	found := false
	for _, x := range R.Sections {
		if x.Key == "paper_wf1" {
			found = true
		}
	}
	if !found {
		t.Errorf("the WF1 LOG block is gone")
	}
	// a run WITHOUT the interlock has no WF1 LIVE block (the dip56 sample)
	M2 := NewModel(0, 100)
	M2.FeedJSONL(d56Lines(t))
	v2, _ := d52View(M2)
	for _, x := range M2.D52.Report(v2, M2).Sections {
		if x.Key == "wf1_live" {
			t.Errorf("a WF1 LIVE block without the interlock")
		}
	}
}

// the lane probe's lines: per lane sent / landed / unseen; a lane where nothing landed is marked
func TestD62LaneProbe(t *testing.T) {
	recs := []string{
		`{"ev":"presend_live_wf1_live_start","kind":"wf1","cfg":{"format":"v1","per_try":40,"guard_program":"GuardWF1test1111111111111111111111111111111","start":{"wf1_size":1.0,"wf1_k":3}},"fail_fee":5120,"break_even_30":0.2176,"t":1}`,
		`{"ev":"presend_live_wf1_lane_probe","kind":"wf1","what":"sent","lane":"helius-ps","n":1,"of":2,"format":"v1","t":2}`,
		`{"ev":"presend_live_wf1_lane_probe","kind":"wf1","what":"landed","lane":"helius-ps","n":1,"res":"g1_no_holder","fee":5005,"format":"v1","t":3}`,
		`{"ev":"presend_live_wf1_lane_probe","kind":"wf1","what":"sent","lane":"jito-ps","n":1,"of":2,"format":"v1","t":4}`,
		`{"ev":"presend_live_wf1_lane_probe","kind":"wf1","what":"unseen","lane":"jito-ps","n":1,"format":"v1","t":5}`,
		`{"ev":"presend_live_wf1_lane_probe","kind":"wf1","what":"sent","lane":"bolt-ps","n":1,"of":2,"format":"v1","t":5}`,
		`{"ev":"presend_live_wf1_lane_probe","kind":"wf1","what":"unseen_but_on_chain","lane":"bolt-ps","n":1,"format":"v1","t":5}`,
		`{"ev":"presend_live_wf1_lane_probe_done","kind":"wf1","format":"v1","tries_per_lane":1,"lanes":{"helius-ps":{"sent":1,"ack_ok":1,"refused":0,"landed_guard":1,"landed_other":0,"unseen":0,"fees":5005},"jito-ps":{"sent":1,"ack_ok":1,"refused":0,"landed_guard":0,"landed_other":0,"unseen":1,"fees":0},"bolt-ps":{"sent":1,"ack_ok":1,"refused":0,"landed_guard":0,"landed_other":0,"unseen":1,"on_chain_unseen":1,"fees":0}},"lanes_seen":["helius-ps"],"live_possible":true,"stop":true,"loaded_data_limit":16777216,"t":6}`,
	}
	var lines [][]byte
	for _, r := range recs {
		lines = append(lines, []byte(r))
	}
	M := NewModel(0, 100)
	M.FeedJSONL(lines)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	v, _ := d52View(M)
	var sec *D43Section
	for _, x := range M.D52.Report(v, M).Sections {
		if x.Key == "wf1_live" {
			sec = x
		}
	}
	if sec == nil {
		t.Fatal("no WF1 LIVE section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, want := range []string{"mode LOG", "LANE PROBE DONE (format v1", "helius-ps", "LANDED 1", "fees 5,005 lamports", "jito-ps", "LANDED 0", "unseen 1 (ON CHAIN but not seen 0)", "unseen 1 (ON CHAIN but not seen 1)", "lanes the engine saw landing (WF1 live may use only these): helius-ps", "STOP: probe tries landed with ANOTHER result than guard error 1 (see other result; loaded-data limit 16,777,216 B)", "CATCH RATE at +30: filled 0 of 0 in-band triggers = n/a"} {
		if !strings.Contains(txt, want) {
			t.Errorf("WF1 LIVE block lacks %q:\n%s", want, txt)
		}
	}
}

// the list reload records: the WF1 LOG block's line (accepted and refused), the list size follows the newest accepted reload
func TestD62ListReload(t *testing.T) {
	lines := d56Lines(t)
	for _, r := range []string{
		`{"ev":"presend_live_wf1_reload","kind":"wf1","ok":true,"wallets":120,"new":44,"dropped":4,"built_unix":1795500000,"built_pkt":"11-25 09:30:00 AM PKT","was":{"wallets":80,"built_unix":1795400000},"split":null,"t":9000000000000000000}`,
		`{"ev":"presend_live_wf1_reload","kind":"wf1","ok":false,"err":"not newer than the list in use","kept":{"wallets":120,"built_unix":1795500000},"t":9000000000000000001}`,
	} {
		lines = append(lines, []byte(r))
	}
	M := NewModel(0, 100)
	M.FeedJSONL(lines)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	w := M.D52.wf1
	if w.reloads != 1 || w.reloadsRefused != 1 || w.listed != 120 {
		t.Fatalf("reloads %+v", w)
	}
	for _, k := range M.D52.paperOrd {
		if strings.HasPrefix(k, "wf1") {
			t.Errorf("paper kind %q from a reload record", k)
		}
	}
	v, _ := d52View(M)
	txt := ""
	for _, x := range M.D52.Report(v, M).Sections {
		if x.Key == "paper_wf1" {
			txt = strings.Join(x.Lines, "\n")
		}
	}
	for _, want := range []string{"list 120 wallets", "list reloads during the run: 1 (newest: wallets on 120, new 44, dropped 4, built 11-25 09:30:00 AM PKT)", "REFUSED 1 (newest: not newer than the list in use; the old list stayed)"} {
		if !strings.Contains(txt, want) {
			t.Errorf("WF1 LOG block lacks %q:\n%s", want, txt)
		}
	}
}
