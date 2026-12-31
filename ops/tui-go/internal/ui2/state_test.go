package ui2

import (
	"fmt"
	"math"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"testing"

	"dipmon/internal/core"
)

const (
	armsNow = 1798196080.0 // 25 Dec 2026 3:54 PM PKT: r147's first 5 minutes
	bothNow = 1798195200.0 // 3:40 PM: r146's last records
)

const sellerRefused = `{"ev":"sl1_file","what":"state","ok":false,"path":"/root/dip/sl1_young.sl1s","err":"30.2 h old (sl1_max_age_h 24)","t":1798196060000000000}`

type statePage struct {
	name string
	tab  int
	page string
}

type stateRun struct {
	name, src, num string
	now            float64
	extra          []string
	pages          []statePage
}

func stateRuns() []stateRun {
	return []stateRun{
		{"arms-r147", "testdata/arms_r147.jsonl", "147", armsNow, nil, []statePage{{"1-now", 0, ""}, {"3-arms-seller", 2, "arm:sl1"}, {"3-arms-recon", 2, "arm:rec1"}, {"5-other", 4, ""}}},
		{"seller-refused", "testdata/arms_r147.jsonl", "147", armsNow, []string{sellerRefused}, []statePage{{"1-now", 0, ""}, {"3-arms-seller", 2, "arm:sl1"}, {"5-other", 4, ""}}},
		{"both-r146", "testdata/both_r146.jsonl", "146", bothNow, nil, []statePage{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-arms-both", 2, "arm:both"}, {"3-arms-both-old", 2, "arm:both+old"}}},
		{"seller-live", "testdata/seller_live.jsonl", "149", armsNow, nil, []statePage{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-arms-seller", 2, "arm:sl1"}, {"5-other", 4, ""}}},
		{"markhor-r153", "testdata/markhor_r153.jsonl", "153", 1798732000, nil, []statePage{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-arms-pools", 2, "arm:mk2p"}, {"3-arms-curve", 2, "arm:mk2"}, {"3-arms-seller3", 2, "arm:sl3"}}},
	}
}

var stateSizes = [][2]int{{200, 60}, {160, 50}, {80, 30}, {50, 30}}

// golden screens of BOTH and SELLER (and RECON) on NOW, TRADES, ARMS and OTHER; every line fits its width
func TestStateScreensGolden(t *testing.T) {
	for _, r := range stateRuns() {
		ctx, L, o := schLoaded(t, r.src, r.num, r.now, r.extra...)
		for _, sz := range stateSizes {
			for _, pg := range r.pages {
				name := fmt.Sprintf("%dx%d_%s_%s.txt", sz[0], sz[1], r.name, pg.name)
				got := RenderScreen(ctx, L, o, sz[0], sz[1], pg.tab, pg.page, false)
				ls := strings.Split(strings.TrimRight(got, "\n"), "\n")
				if len(ls) != sz[1] {
					t.Errorf("%s: %d lines, want %d", name, len(ls), sz[1])
				}
				for i, l := range ls {
					if w := sw(l); w > sz[0] {
						t.Errorf("%s line %d: %d cells > %d", name, i, w, sz[0])
					}
				}
				gp := filepath.Join("testdata/golden", name)
				if *update {
					if err := os.WriteFile(gp, []byte(got), 0o644); err != nil {
						t.Fatal(err)
					}
					continue
				}
				want, err := os.ReadFile(gp)
				if err != nil {
					t.Fatalf("%s: %v (go test -run TestStateScreensGolden -update)", name, err)
				}
				if string(want) != got {
					t.Errorf("%s differs from the golden screen", name)
				}
			}
		}
	}
}

// what the owner looks for, at the phone's size and on a wide screen
func TestStateContent(t *testing.T) {
	at := func(r stateRun, w, h, tab int, page string) string {
		ctx, L, o := schLoaded(t, r.src, r.num, r.now, r.extra...)
		return RenderScreen(ctx, L, o, w, h, tab, page, false)
	}
	has := func(what, s string, want ...string) {
		t.Helper()
		for _, x := range want {
			if !strings.Contains(s, x) {
				t.Errorf("%s: no %q in\n%s", what, x, s)
			}
		}
	}
	rs := stateRuns()
	log, refused, both, live := rs[0], rs[1], rs[2], rs[3]
	for _, z := range [][2]int{{50, 30}, {160, 50}, {200, 60}} {
		n := fmt.Sprintf("%dx%d ", z[0], z[1])
		has(n+"NOW, SELLER in log", at(log, z[0], z[1], 0, ""), "◐ SELLER", "1w -0.012p", "● BOTH", "0f 0W +0.000")
		has(n+"OTHER, SELLER in log", at(log, z[0], z[1], 4, ""), "LOG · paper only, never in NET", "both models armed 2 coins (48 slots)", "paper buys 1, won 0, early 1",
			"paper net -0.0123 ◎ plain / -0.0123 ◎ cautious")
		has(n+"ARMS, SELLER in log", at(log, z[0], z[1], 2, "arm:sl1"), "◐ SELLER (P)", "-0.012", "◐ LOG")
		has(n+"OTHER, refused", at(refused, z[0], z[1], 4, ""), "start file refused, nothing is scored")
		has(n+"NOW, refused", at(refused, z[0], z[1], 0, ""), "▲ SELLER start file refused")
		has(n+"NOW, BOTH", at(both, z[0], z[1], 0, ""), "● BOTH", "4f 3W +0.1")
		has(n+"ARMS, BOTH", at(both, z[0], z[1], 2, "arm:both"), "● BOTH (P)", "● LIVE")
		has(n+"NOW, SELLER live", at(live, z[0], z[1], 0, ""), "● SELLER", "2f 1W +0.0", "● BOTH", "2f 2W +0.0")
		has(n+"OTHER, SELLER live", at(live, z[0], z[1], 4, ""), "LIVE · real buys 2, won 1, net +0.0")
	}
	s := at(log, 200, 60, 2, "arm:sl1")
	has("the panel", s, "buys right behind a big holder's sale that two models see coming", "◐ RECON (P)", "◐ MC3 (P)", "◐ BOUNCER (P)", "never in NET", "TOTAL")
	if strings.Contains(s, "(?)") || strings.Contains(s, "SR1") || strings.Contains(s, "SL1") {
		t.Errorf("an engine key or an unknown type on ARMS:\n%s", s)
	}
	// every tab at every size: no engine name of the two arms is left
	for _, r := range rs {
		for tab := 0; tab < 6; tab++ {
			if s := at(r, 160, 50, tab, ""); strings.Contains(s, "SR1") || strings.Contains(s, "SL1") {
				t.Errorf("%s tab %d shows an engine key:\n%s", r.name, tab+1, s)
			}
		}
	}
}

var reArmRow = regexp.MustCompile(`^│ .([●◐○]) (\S+(?: \S+)?) \((P|R)\)\s+(\S+)\s+(\S+)`)

// ARMS' TOTAL lines are the sums of the rows as printed, the new arms among them: live = NET's pre-send, paper = the arms in log (a live
// arm's paper stands on its row only: the screen's rule since dip70)
func TestStateTotals(t *testing.T) {
	for _, r := range stateRuns() {
		ctx, L, o := schLoaded(t, r.src, r.num, r.now, r.extra...)
		s := RenderScreen(ctx, L, o, 200, 60, 2, "", false)
		var live, paper float64
		nl, np := 0, 0
		var gl, gp float64
		var gnl, gnp int
		for _, l := range strings.Split(s, "\n") {
			if m := reArmRow.FindStringSubmatch(l); m != nil {
				if x, err := strconv.ParseFloat(m[4], 64); err == nil {
					live += x
					nl++
				}
				if x, err := strconv.ParseFloat(m[5], 64); err == nil && m[1] == "◐" {
					paper += x
					np++
				}
			}
			if i := strings.Index(l, "● live "); i >= 0 && strings.Contains(l, "NET's pre-send") {
				fmt.Sscanf(l[i+len("● live "):], "%d arms %f", &gnl, &gl)
			}
			if i := strings.Index(l, "◐ paper "); i >= 0 && strings.Contains(l, "never in NET") {
				fmt.Sscanf(l[i+len("◐ paper "):], "%d arms %f", &gnp, &gp)
			}
		}
		v := core.BuildView(ctx, -1)
		if nl == 0 || nl != gnl || math.Abs(live-gl) > 0.0006*float64(nl) || math.Abs(gl-float64(v.PS.Net)/1e9) > 0.0006 {
			t.Errorf("%s: %d rows' live %+.3f, TOTAL %d arms %+.3f, NET's pre-send %+.4f", r.name, nl, live, gnl, gl, float64(v.PS.Net)/1e9)
		}
		if np == 0 || np != gnp || math.Abs(paper-gp) > 0.0006*float64(np) {
			t.Errorf("%s: %d rows' paper %+.3f, TOTAL %d arms %+.3f", r.name, np, paper, gnp, gp)
		}
	}
}
