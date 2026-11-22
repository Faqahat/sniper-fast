package core

import (
	"bytes"
	"encoding/json"
	"strings"
	"testing"
)

// dip59: the BT entry limit. The dip57 sample with its paper records as dip59 writes them at limit 0.95 (the record names the
// limit; "alt" = the cells at the reference 0.96) plus one reference-only paper record. Without a "limit" field the block is
// dip57's (TestD57BTLogAndLive holds that).
func TestD59LimitVsReference(t *testing.T) {
	var out [][]byte
	alt := 0
	for _, l := range d57Lines(t) {
		if !bytes.Contains(l, []byte(`"ev":"presend_live_bt_paper"`)) {
			out = append(out, l)
			continue
		}
		var o map[string]any
		if err := json.Unmarshal(l, &o); err != nil {
			t.Fatal(err)
		}
		o["limit"] = 0.95
		// the reference cells: the own cells with every pnl + 0.01 SOL
		cells := map[string]any{}
		for k, v := range mapOf(o["cells"]) {
			c := map[string]any{}
			for a, b := range mapOf(v) {
				c[a] = b
			}
			if p, ok := numOf(c["pnl"]); ok {
				c["pnl"] = p + 0.01
			}
			cells[k] = c
		}
		o["alt"] = map[string]any{"limit": 0.96, "cells": cells}
		b, _ := json.Marshal(o)
		out = append(out, b)
		if alt == 0 {
			// one dump that only reached 0.96: a reference-only record (not a paper record of the window's own limit)
			o["ev"] = "presend_live_bt_paper_alt"
			delete(o, "cells")
			b, _ := json.Marshal(o)
			out = append(out, b)
		}
		alt++
	}
	if alt == 0 {
		t.Fatal("no paper record in the sample")
	}
	M := NewModel(0, 100)
	M.FeedJSONL(out)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	b := M.D52.bt
	if !b.limSeen || b.lim[1] != 0.95 || b.altOnly != 1 {
		t.Fatalf("limits %v %v %v", b.limSeen, b.lim, b.altOnly)
	}
	for q := 0; q < 3; q++ {
		s := b.seq[q]
		// the active limit: the own cells (as dip57); the reference: one more fill (the reference-only record), each +0.01
		if s.Fills[1][0] != 1 || s.R96Fills[1][0] != 2 {
			t.Errorf("seq %s fills %v r96 %v", btSeq[q], s.Fills[1][0], s.R96Fills[1][0])
		}
		if d := s.R96Pnl[1][0] - 2*(s.Pnl[1][0]+0.01); d > 1e-12 || d < -1e-12 {
			t.Errorf("seq %s r96 pnl %v own %v", btSeq[q], s.R96Pnl[1][0], s.Pnl[1][0])
		}
	}
	if b.papers != int64(alt) {
		t.Errorf("papers %d want %d (the reference-only record is not one)", b.papers, alt)
	}
	sec, _ := d57Sec(t, M, "paper_bt")
	if sec == nil {
		t.Fatal("no BT section")
	}
	found := false
	for _, l := range sec.Lines {
		if strings.HasPrefix(l, "dip59 ENTRY LIMIT") {
			found = true
			if !strings.Contains(l, "BT2 alone 0.95") || !strings.Contains(l, "vs 0.96") || !strings.Contains(l, "1 dump(s) reached 0.96 only") {
				t.Errorf("line %q", l)
			}
		}
	}
	if !found {
		t.Errorf("no limit line: %v", sec.Lines)
	}
}
