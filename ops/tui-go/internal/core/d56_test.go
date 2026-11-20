package core

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip56: the WF1 LOG block. testdata/dip56/sample_wf1_records.ndjson = the records of the engine's own test
// `dip56_feed_records_and_totals` (DIP56_DUMP): an accepted preload of 80 wallets, one trigger on an armed token (rank 7, fillable
// at every row, our T2 on the token, ata_ok 1), one on a token that is not armed, the hour record (10 armed token-slots, 30
// would-send tries), the run_end totals.

func d56Lines(t *testing.T) [][]byte {
	b, err := os.ReadFile(filepath.Join("testdata", "dip56", "sample_wf1_records.ndjson"))
	if err != nil {
		t.Fatal(err)
	}
	return bytes.Split(bytes.TrimSpace(b), []byte("\n"))
}

func TestD56WF1Log(t *testing.T) {
	lines := d56Lines(t)
	M := NewModel(0, 100)
	M.FeedJSONL(lines)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	D := M.D52
	w := D.wf1
	if w == nil || !w.hasStart || !w.runs || w.listed != 80 || w.hours != 1 || w.trigs != 2 || w.pend != 0 {
		t.Fatalf("wf1 %+v", w)
	}
	if w.armedSlots != 10 || w.tries != 30 || w.bill != 153300 || w.trigArmed != 1 || w.trigUnarmed != 1 || w.rows[1].Fills[0] != 1 || w.rows[1].Net[0] != w.rows[1].Sum[0]-2_100_000-153_300 {
		t.Fatalf("hour sums %+v", w)
	}
	// WF1 is PAPER: no generic paper kind, no arm-kind row, no trade, the run total untouched
	for _, k := range D.paperOrd {
		if strings.HasPrefix(k, "wf1") {
			t.Errorf("paper kind %q from a WF1 record", k)
		}
	}
	v, _ := d52View(M)
	for _, a := range v.Kinds {
		if a.Kind == "wf1" {
			t.Errorf("a WF1 arm-kind row: %+v", a)
		}
	}
	if v.Total != 0 || len(v.Trades) != 0 {
		t.Errorf("WF1 leaked into the run: total %d trades %d", v.Total, len(v.Trades))
	}
	R := D.Report(v, M)
	var sec *D43Section
	for _, x := range R.Sections {
		if x.Key == "paper_wf1" {
			sec = x
		}
	}
	if sec == nil {
		t.Fatalf("no WF1 section: %v", R.Sections)
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, want := range []string{"PAPER", "mode LOG", "list 80 wallets", "preload OK", "history 287.5 h", "armed token-slots 10", "would-send tries 30 = 0.000153 SOL (3 per armed token-slot at 5,110 lamports)",
		"listed buys seen 2", "triggers on ARMED tokens 1", "on tokens NOT armed 1", "the arm rule caught 50.0% of the triggers", "curve at +15 against the band: inside 100.0% (1)", "+15", "first 10 100.0%",
		"triggers with another kind of ours on the token: t2 1", "ata_ok): 1 of 2", "1 hour record(s)", "engine's run_end: armed token-slots 10"} {
		if !strings.Contains(txt, want) {
			t.Errorf("WF1 block lacks %q:\n%s", want, txt)
		}
	}
	// the trigger records AFTER the newest hour record count on top (a run that is still going): feed the same file without its hour record
	var noHour [][]byte
	for _, l := range lines {
		if !bytes.Contains(l, []byte(`"presend_live_wf1_hour"`)) && !bytes.Contains(l, []byte(`"ev":"run_end"`)) {
			noHour = append(noHour, l)
		}
	}
	M2 := NewModel(0, 100)
	M2.FeedJSONL(noHour)
	w2 := M2.D52.wf1
	if w2.hours != 0 || w2.pend != 2 || w2.pTrigArmed != 1 || w2.pTrigUnarmed != 1 || w2.pRows[1].Fills[0] != 1 || w2.pRows[1].Sum[0] != w.rows[1].Sum[0] {
		t.Fatalf("pending %+v", w2)
	}
	v2, _ := d52View(M2)
	t2 := strings.Join(M2.D52.secWF1().Lines, "\n")
	_ = v2
	if !strings.Contains(t2, "NO hour record yet") || !strings.Contains(t2, "triggers on ARMED tokens 1") {
		t.Errorf("no-hour view:\n%s", t2)
	}
	t.Log("\n" + txt)
}

// a run without WF1 records: no WF1 section (the dip55 sample)
func TestD56AbsentWithoutItsRecords(t *testing.T) {
	M := NewModel(0, 100)
	M.FeedJSONL(d55Lines(t))
	if M.D52.wf1 != nil || M.D52.secWF1() != nil {
		t.Fatal("WF1 state from dip55 records")
	}
}
