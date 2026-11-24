package core

import (
	"strings"
	"testing"
)

// dip61: the try timing in force (the "dip61" ledger-mode keys / the dl1 record's values) and the slot+1 shadow's counts from the
// engine's presend_live_bt_dl1 record. Without any dip61 record: no line (TestD57BTLogAndLive holds dip57's section).
func TestD61TimingAndShadow(t *testing.T) {
	base := d57Lines(t)
	M := NewModel(0, 100)
	M.FeedJSONL(base)
	if l, j := M.D52.d61Lines(); l != nil || j != nil {
		t.Fatalf("no dip61 record: no line, got %q", l)
	}
	extra := [][]byte{
		[]byte(`{"ev":"presend_live_ledger_mode","ok":true,"dip61":{"bt_gap_ms":18},"was":{"dip61":{"bt_gap_ms":0}},"path":"x","t":1795400000000000000}`),
		[]byte(`{"ev":"presend_live_ledger_mode","ok":true,"dip61":{"bt2_k":3},"was":{"dip61":{"bt2_k":null}},"path":"x","t":1795400000000000001}`),
		// an older shadow record, then the newest one (running counts: the newest wins)
		[]byte(`{"ev":"presend_live_bt_dl1","kind":"bt","bt1":{"landed":0},"bt2":{"landed":10,"on_time":4,"late1":5,"later":1,"would_fill":1,"would_fill_windows":1,"would_no":4,"unknown":0},"lead_tries":0,"values":{"bt_gap_ms":0,"bt_lead_ms":0,"bt_deadline_slots":0,"bt1_k":null,"bt2_k":null,"bt_cu_price":null,"rearm_k":null,"rearm_cu_price":null},"t":1795400000000000002}`),
		[]byte(`{"ev":"presend_live_bt_dl1","kind":"bt","bt1":{"landed":40,"on_time":18,"late1":20,"later":2,"would_fill":3,"would_fill_windows":2,"would_no":17,"unknown":0},"bt2":{"landed":200,"on_time":90,"late1":100,"later":10,"would_fill":12,"would_fill_windows":9,"would_no":88,"unknown":0},"lead_tries":7,"values":{"bt_gap_ms":18,"bt_lead_ms":0,"bt_deadline_slots":1,"bt1_k":null,"bt2_k":3,"bt_cu_price":7000,"rearm_k":null,"rearm_cu_price":20000},"t":1795400000000000003}`),
	}
	M = NewModel(0, 100)
	M.FeedJSONL(append(append([][]byte{}, base...), extra...))
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	D := M.D52
	if D.bt == nil || D.bt.dl1 == nil {
		t.Fatal("the dl1 record was not kept")
	}
	if got := []string{D.d61Val("bt_gap_ms"), D.d61Val("bt2_k"), D.d61Val("bt_deadline_slots"), D.d61Val("bt1_k"), D.d61Val("bt_cu_price"), D.d61Val("rearm_cu_price")}; strings.Join(got, ",") != "18,3,1,,7000,20000" {
		t.Errorf("values %q", got)
	}
	lines, j := D.d61Lines()
	if len(lines) != 2 || j == nil {
		t.Fatalf("lines %q", lines)
	}
	for _, want := range []string{"dip61 TRY TIMING", "a burst per armed slot, 18 ms apart", "deadline = armed slot + 1", "/ BT2 3", "BT CU price 7000", "CU price 20000"} {
		if !strings.Contains(lines[0], want) {
			t.Errorf("timing line %q lacks %q", lines[0], want)
		}
	}
	for _, want := range []string{"dip61 SLOT+1 SHADOW", "BT1 40: in their slot 18 (45.0%), one slot late 20 (50.0%), later 2", "WOULD FILL at slot+1: 3 tries in 2 windows (would not 17)",
		"BT2 200: in their slot 90 (45.0%), one slot late 100 (50.0%), later 10", "12 tries in 9 windows", "tries signed inside the lead 7"} {
		if !strings.Contains(lines[1], want) {
			t.Errorf("shadow line %q lacks %q", lines[1], want)
		}
	}
	// the BT LIVE section carries them when it is shown
	if sec, _ := d57Sec(t, M, "bt_live"); sec != nil {
		n := 0
		for _, l := range sec.Lines {
			if strings.HasPrefix(l, "dip61 ") {
				n++
			}
		}
		if n != 2 {
			t.Errorf("the BT LIVE section has %d dip61 lines", n)
		}
	}
	// only the shadow record, nothing set: the shadow line alone
	M = NewModel(0, 100)
	M.FeedJSONL(append(append([][]byte{}, base...), extra[2]))
	lines, _ = M.D52.d61Lines()
	if len(lines) != 1 || !strings.HasPrefix(lines[0], "dip61 SLOT+1 SHADOW") || strings.Contains(lines[0], "BT1") {
		t.Errorf("lines %q", lines)
	}
}
