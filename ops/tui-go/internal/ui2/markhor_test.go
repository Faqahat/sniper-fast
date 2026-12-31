package ui2

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"dipmon/internal/core"
	"dipmon/internal/ui"
)

func TestMarkhorContent(t *testing.T) {
	ctx, L, o := schLoaded(t, "testdata/markhor_r153.jsonl", "153", 1798732000)
	need := func(w, h, tab int, page string, want ...string) {
		t.Helper()
		got := RenderScreen(ctx, L, o, w, h, tab, page, false)
		for _, x := range want {
			if !strings.Contains(got, x) {
				t.Errorf("%dx%d tab %d %s: no %q in\n%s", w, h, tab+1, page, x, got)
			}
		}
	}
	for _, sz := range [][2]int{{80, 40}, {120, 50}, {200, 60}} {
		need(sz[0], sz[1], 2, "arm:mk2p", "MARKHOR POOLS (P)", "SELLER 3 (P)", "MARKHOR CURVE (P)", "SELLER2 (P)", "SWEEP (P)", "NOT in NET", "4 / 20", "0.300", "0.800", "of the route test")
		need(sz[0], sz[1], 0, "", "curve arms -0.0343", "pools +0.1390", "whole wallet", "MARKHOR POOLS 4f 3W")
		need(sz[0], sz[1], 1, "", "POOLS", "SELLER 3")
	}
	need(50, 30, 2, "arm:mk2p", "MARK", "POOL", "SELLER 3 (P)", " w.pools ")
	need(50, 60, 0, "", "curve arms -0.0343")
}

// The run list reads no journal: an ended run without a saved summary waits until it is opened (Learn), a running one until it has a snapshot.
func TestListReadsNothing(t *testing.T) {
	dir := t.TempDir()
	b, err := os.ReadFile("testdata/both_r146.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	for _, r := range []string{"146", "147"} {
		if err := os.WriteFile(filepath.Join(dir, "dip_ams_r"+r+".jsonl"), b, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	price := core.NewPrice(60, false)
	e, _ := Explorer(dir, ui.Options{Version: "test"}, price, "")
	e.Scan()
	e.SeedCache()
	e.ComputeAll()
	if _, sums := e.Runs(); len(sums) != 0 {
		t.Fatalf("%d runs were read", len(sums))
	}
	if s := e.ListText(); strings.Count(s, "not read yet") != 2 {
		t.Errorf("list:\n%s", s)
	}
	if s := ui.ExplorerScreen(e, 120, 40, false); !strings.Contains(s, "enter opens it") {
		t.Errorf("screen:\n%s", s)
	}
	p := filepath.Join(dir, "dip_ams_r146.jsonl")
	ctx := e.NewCtx(p, price)
	ctx.Src.LoadAll(1<<20, 0, nil)
	e.Learn(p, ctx)
	e2, _ := Explorer(dir, ui.Options{Version: "test"}, price, "")
	e2.Scan()
	if n := e2.SeedCache(); n != 1 {
		t.Errorf("%d summaries saved", n)
	}
	// the same run from another machine: other file times, the same size
	old := time.Unix(1_700_000_000, 0)
	if err := os.Chtimes(p, old, old); err != nil {
		t.Fatal(err)
	}
	e3, _ := Explorer(dir, ui.Options{Version: "test"}, price, "")
	e3.Scan()
	if n := e3.SeedCache(); n != 1 {
		t.Errorf("a copy's summary was not taken (%d)", n)
	}
	e3.CacheOnly = false // --build-missing
	e3.ComputeAll()
	if _, sums := e3.Runs(); len(sums) != 2 {
		t.Errorf("--build-missing read %d", len(sums))
	}
}
