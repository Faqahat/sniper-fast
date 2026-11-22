package core

import (
	"bytes"
	"encoding/json"
	"strings"
	"testing"
)

// dip60: the BT holder skip. The dip57 sample with its window and paper records marked as dip60 writes them with
// bt1_max_holder_pct set (skip_k.bt1 = "bt_holder" on BT1-armed records; "skip" = the either-sequence key when BT2 did not arm
// it) and the cmp records' fills carrying the holders. Without "skip_k" no holder-skip line (TestD57BTLogAndLive holds dip57's).
func TestD60HolderSkip(t *testing.T) {
	var out [][]byte
	nw, np, nf := 0, 0, 0
	for _, l := range d57Lines(t) {
		isW := bytes.Contains(l, []byte(`"ev":"presend_live_bt_win"`))
		isP := bytes.Contains(l, []byte(`"ev":"presend_live_bt_paper"`))
		isC := bytes.Contains(l, []byte(`"ev":"presend_live_bt_cmp"`))
		if !isW && !isP && !isC {
			out = append(out, l)
			continue
		}
		var o map[string]any
		if err := json.Unmarshal(l, &o); err != nil {
			t.Fatal(err)
		}
		arm := mapOf(o["arm"])
		b1, _ := arm["bt1"].(bool)
		b2, _ := arm["bt2"].(bool)
		if isC {
			if f := mapOf(o["fill"]); f != nil {
				f["hold"] = map[string]any{"top1": 12.5 + float64(nf), "top3": 30.0, "bund": 40.0, "dev": nil, "age": 30}
				f["would_skip"] = "bt_bundle"
				nf++
			}
		} else {
			o["hold"] = map[string]any{"top1": 25.0, "top3": 40.0, "bund": 10.0, "dev": 1.0, "age": 30}
			sk := map[string]any{"bt1": nil, "bt2": nil}
			if b1 {
				sk["bt1"] = "bt_holder"
				o["would_skip"] = "bt_holder"
			}
			o["skip_k"] = sk
			if b1 && !b2 {
				o["skip"] = "bt_holder"
			} else {
				o["skip"] = nil
			}
			if isW {
				nw++
			} else {
				np++
			}
		}
		b, _ := json.Marshal(o)
		out = append(out, b)
	}
	if nw == 0 || np == 0 {
		t.Fatal("no window / paper record in the sample")
	}
	M := NewModel(0, 100)
	M.FeedJSONL(out)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	b := M.D52.bt
	if !b.hSeen {
		t.Fatal("skip not seen")
	}
	// BT1's sequence: every non-blocked window skipped by the holder key; its +20 cells = the skipped cells
	s := &b.seq[0]
	if got := b.hWin[0].Get("bt_holder"); float64(got) != s.Windows || s.Windows == 0 {
		t.Errorf("bt1 skipped %d of %v windows", got, s.Windows)
	}
	if b.hFills[0] != s.Fills[1][0] || b.hPnl[0] != s.Pnl[1][0] {
		t.Errorf("bt1 skipped cells %v %v vs %v %v", b.hFills[0], b.hPnl[0], s.Fills[1][0], s.Pnl[1][0])
	}
	if b.hWin[1].Len() != 0 || b.hFills[1] != 0 {
		t.Errorf("bt2 never skipped: %v %v", b.hWin[1].Len(), b.hFills[1])
	}
	if len(b.fTop1) != nf || int(b.fWould) != nf {
		t.Errorf("fill holders %d would %d want %d", len(b.fTop1), b.fWould, nf)
	}
	sec, _ := d57Sec(t, M, "paper_bt")
	if sec == nil {
		t.Fatal("no BT section")
	}
	found, foundH := false, false
	for _, l := range sec.Lines {
		if strings.HasPrefix(l, "dip60 HOLDER SKIP") {
			found = true
			if !strings.Contains(l, "BT1 alone bt_holder") || !strings.Contains(l, "without them") {
				t.Errorf("line %q", l)
			}
		}
		if strings.HasPrefix(l, "dip60 holders:") {
			foundH = true
			if nf > 0 && !strings.Contains(l, "live fills") {
				t.Errorf("line %q", l)
			}
		}
	}
	if !found || !foundH {
		t.Errorf("no holder lines: %v", sec.Lines)
	}
}
