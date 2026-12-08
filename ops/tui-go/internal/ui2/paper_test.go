package ui2

import (
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
)

// ---- dip70 PAPER (the SYNTHETIC fixtures of testdata/make_paper_fixture.py)

const (
	paperLiveNow  = 1796727660.0 // 8 Dec 2026 4:01 PM PKT: the live fixture's last status + 1 min
	paperDriftNow = 1796725100.0 // 3:18 PM: the live fixture cut before the alarm went off
	paperLogNow   = 1796724060.0 // 3:01 PM: the log fixture's last status + 1 min
)

// paperDriftFx: the live fixture up to (without) the paper_drift record that turns T2's alarm off
func paperDriftFx(t testing.TB) string {
	b, err := os.ReadFile("testdata/paper_live.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	var keep []string
	for _, l := range strings.Split(strings.TrimRight(string(b), "\n"), "\n") {
		if strings.Contains(l, `"ev":"paper_drift"`) && strings.Contains(l, `"alarm":false`) {
			break
		}
		keep = append(keep, l)
	}
	p := filepath.Join(t.TempDir(), "paper_drift.jsonl")
	if err := os.WriteFile(p, []byte(strings.Join(keep, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

// golden screens of the new paper: ARMS with a live arm (T2 new, T2 old after p, RA), with the drift alarm on (and NOW's
// NEEDS YOU), and with the log arms (ZZ9 from the common shape, LR1 unsupported, MH1 borrowed)
func TestPaperScreensGolden(t *testing.T) {
	type run struct {
		name, src, num string
		now            float64
		pages          [][3]string // name, tab, page
	}
	runs := []run{
		{"paper-live", "testdata/paper_live.jsonl", "130", paperLiveNow, [][3]string{{"3-arms", "2", "arm:t2"}, {"3-arms-old", "2", "arm:t2+old"}, {"3-arms-ra", "2", "arm:rearm"}}},
		{"paper-drift", paperDriftFx(t), "132", paperDriftNow, [][3]string{{"3-arms", "2", "arm:t2"}, {"1-now", "0", ""}}},
		{"paper-log", "testdata/paper_log.jsonl", "131", paperLogNow, [][3]string{{"3-arms-zz9", "2", "arm:zz9"}, {"3-arms-lr1", "2", "arm:lr1"}, {"3-arms-mh1", "2", "arm:mh1"}}},
	}
	for _, r := range runs {
		ctx, L, o := schLoaded(t, r.src, r.num, r.now)
		for _, sz := range [][2]int{{200, 50}, {120, 40}, {80, 30}, {50, 30}} {
			for _, pg := range r.pages {
				name := fmt.Sprintf("%dx%d_%s_%s.txt", sz[0], sz[1], r.name, pg[0])
				got := RenderScreen(ctx, L, o, sz[0], sz[1], int(pg[1][0]-'0'), pg[2], false)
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
					t.Fatalf("%s: %v (go test -run TestPaperScreensGolden -update)", name, err)
				}
				if string(want) != got {
					t.Errorf("%s differs from the golden screen", name)
				}
			}
		}
	}
}

var reNum = regexp.MustCompile(`[+-]?\d+\.\d+`)

// what ARMS shows: a live arm (paper ± σ, live paired, fills live / paper, trust, the owner's bar, the drift line, the chart's
// paper line, each fill's window paper), a log arm, an arm from the common shape, an unsupported arm (the word, the why, no number)
func TestPaperArmsContent(t *testing.T) {
	ctx, L, o := schLoaded(t, "testdata/paper_live.jsonl", "130", paperLiveNow)
	s := RenderScreen(ctx, L, o, 150, 45, 2, "arm:t2", false)
	for _, want := range []string{"paper v2 e3b351de2cad", "▸● T2", "+0.878 ✓", "● RA", "PAPER · model v2", "paper   +0.8775 ± 0.0958 ◎", "live    +0.9028 ◎ paired",
		"fills   36 live · 34.9 paper", "windows 72 · 72 paired", "trust   ✓ ok · landing own", "PAPER · OWNER'S BAR", "✓ inside · 72 windows",
		"total  ✓ ok   paper − live -0.025 ◎ ≤ 0.181 or 2σ 0.192 · z -0.3", "sign   ✓ ok   same sign 100% ≥ 85% (ideal 90% − 5)",
		"agree  ✓ ok   fill agreement 87% ≥ 79% (ideal 84% − 5)", "rate   ✓ ok   fill rate -3% (paper vs live, ±15%)", "drift  ○ off  alarm off",
		"· run · z +1.7 · raised 1×", "┅ paper (model v2)", "p +0.0522", "p old paper"} {
		if !strings.Contains(s, want) {
			t.Errorf("ARMS (T2, new paper) lacks %q", want)
		}
	}
	for _, gone := range []string{"PAPER · its shadow", "all windows", "row c"} {
		if strings.Contains(s, gone) {
			t.Errorf("ARMS (T2, new paper) shows the old paper: %q", gone)
		}
	}
	// the drift alarm on
	ctx, L, o = schLoaded(t, paperDriftFx(t), "132", paperDriftNow)
	d := RenderScreen(ctx, L, o, 150, 45, 2, "arm:t2", false)
	for _, want := range []string{"+0.546 ✗", "trust   ✗ drift", "✗ OUTSIDE · 46 windows", "total  ✗ FAIL paper − live +0.174 ◎ > 0.150 or 2σ 0.155 · z +2.2",
		"drift  ▲ ON   alarm on"} {
		if !strings.Contains(d, want) {
			t.Errorf("ARMS (T2 drift) lacks %q", want)
		}
	}
	if n := RenderScreen(ctx, L, o, 200, 50, 0, "", false); !strings.Contains(n, "▲ paper drift on T2: propose a model refresh") {
		t.Error("NOW: no NEEDS YOU line for the drift")
	}
	// the log arms
	ctx, L, o = schLoaded(t, "testdata/paper_log.jsonl", "131", paperLogNow)
	z := RenderScreen(ctx, L, o, 150, 45, 2, "arm:zz9", false)
	for _, want := range []string{"paper v2 e3b351de2cad · dropped 2", "▸◐ ZZ9", "+0.013 ~", "ZZ9", "◐ LOG", "an arm this monitor has no code for", "not live in this run",
		"paper   +0.0127 ± 0.0128 ◎", "would   3.9 of 25 windows", "trust   ~ rough · landing own", "RECENT PAPER", "f 0.34 · if filled +0.0061",
		"◐ HM1", "+0.027 ~", "◐ MH1", "-0.025 ≈", "◐ LR1            — unsupported", "◐ GD             — unsupported", "paper  3 arms    +0.015"} {
		if !strings.Contains(z, want) {
			t.Errorf("ARMS (ZZ9) lacks %q", want)
		}
	}
	if strings.Contains(z, "OWNER'S BAR") {
		t.Error("a log arm with the owner's bar")
	}
	for _, k := range []string{"lr1", "gd"} {
		u := RenderScreen(ctx, L, o, 150, 45, 2, "arm:"+k, false)
		if !strings.Contains(u, "unsupported") || !strings.Contains(u, "PAPER · model v2") {
			t.Errorf("%s: not unsupported", k)
		}
		// the PAPER card: the word and the why, no number at all
		var card []string
		lines := strings.Split(u, "\n")
		for i, l := range lines {
			if bj := strings.Index(l, "╭─ PAPER · model v2"); bj >= 0 {
				j := len([]rune(l[:bj]))
				for _, x := range lines[i+1:] {
					if len([]rune(x)) <= j || strings.HasPrefix(string([]rune(x)[j:]), "╰") {
						break
					}
					seg := string([]rune(x)[j:])
					if reNum.MatchString(seg) {
						t.Errorf("%s: a number in the unsupported card: %q", k, seg)
					}
					card = append(card, seg)
				}
			}
		}
		why := map[string]string{"lr1": "reactive arm", "gd": "PumpSwap pool"}[k]
		if !strings.Contains(strings.Join(card, " "), why) {
			t.Errorf("%s: no why in its card:\n%s", k, strings.Join(card, "\n"))
		}
		if !strings.Contains(u, "unsupported)") { // the chart: no paper line, and it says why
			t.Errorf("%s: the chart does not say unsupported", k)
		}
	}
	if !strings.Contains(RenderScreen(ctx, L, o, 200, 50, 0, "", false), "paper model refused, v2 stays in use: paper_model_v3.json") {
		t.Error("NOW: no NEEDS YOU line for the refused model")
	}
	if !strings.Contains(RenderScreen(ctx, L, o, 150, 45, 4, "", false), "a new model REFUSED") {
		t.Error("OTHER: no PAPER line")
	}
	if a := RenderScreen(ctx, L, o, 150, 45, 2, "arm:t2", false); !strings.Contains(a, "not judged yet: needs 10 windows with a crossing (6 so far)") {
		t.Error("T2 with 6 windows: the bar is judged")
	}
}

// p switches the new paper and the old one (ARMS: the cards, the list, the chart, the footer, the tab bar's cell); a run without
// the new paper: p changes nothing
func TestPaperToggle(t *testing.T) {
	ctx, L, o := schLoaded(t, "testdata/paper_live.jsonl", "130", paperLiveNow)
	m := screenModel(ctx, L, o, 150, 45)
	key(m, "3")
	s := ansiStrip(m.render(150, 45))
	if !strings.Contains(s, "PAPER · model v2") || !strings.Contains(s, "p old paper") || strings.Contains(s, "its shadow") {
		t.Fatal("ARMS: not the new paper by default")
	}
	key(m, "p")
	s = ansiStrip(m.render(150, 45))
	for _, want := range []string{"PAPER · its shadow", "all windows", "┅ paper (row c, all windows)", "p new paper", "+0.948", "OLD paper (shadow row c"} {
		if !strings.Contains(s, want) {
			t.Errorf("p: the old paper lacks %q", want)
		}
	}
	if strings.Contains(s, "PAPER · model v2") || strings.Contains(s, "OWNER'S BAR") {
		t.Error("p: the new paper stays")
	}
	key(m, "p")
	s = ansiStrip(m.render(150, 45))
	if !strings.Contains(s, "PAPER · model v2") || strings.Contains(s, "its shadow") || !strings.Contains(s, "new paper (model v2): p for the old") {
		t.Error("p again: not the new paper")
	}
	// the old r126 copy (no paper records): p changes nothing, the footer has no p
	ctx, L, o = loaded(t)
	m = screenModel(ctx, L, o, 150, 45)
	key(m, "3")
	before := ansiStrip(m.render(150, 45))
	key(m, "p")
	after := ansiStrip(m.render(150, 45))
	if strings.Contains(before, "p old paper") || strings.Contains(before, "paper v2") || !strings.Contains(after, "no new paper in this run") {
		t.Fatal("r126: a p key / paper cell without the new paper")
	}
	strip := func(s string) string { // the flash note aside, the same screen
		ls := strings.Split(s, "\n")
		return strings.Join(ls[:len(ls)-1], "\n")
	}
	if strip(before) != strip(after) {
		t.Fatal("r126: p changed the screen")
	}
}

// the tab bar's cell: the model and its sha, dropped when > 0; shorter on a narrow screen; none on an old run
func TestPaperHeaderCell(t *testing.T) {
	ctx, L, o := schLoaded(t, "testdata/paper_log.jsonl", "131", paperLogNow)
	for _, c := range []struct {
		w    int
		want string
		gone string
	}{{200, "paper v2 e3b351de2cad · dropped 2", ""}, {120, "paper v2 e3b351de2cad · dropped 2", ""}, {80, "dropped 2", "paper v2"}} {
		s := RenderScreen(ctx, L, o, c.w, 40, 0, "", false)
		bar := ""
		for _, l := range strings.Split(s, "\n") {
			if strings.Contains(l, "1 NOW") {
				bar = l
				break
			}
		}
		if !strings.Contains(bar, c.want) || (c.gone != "" && strings.Contains(bar, c.gone)) || !strings.Contains(bar, "1 NOW") {
			t.Errorf("%d cols: tab bar %q", c.w, bar)
		}
	}
	ctx, L, o = schLoaded(t, "testdata/paper_live.jsonl", "130", paperLiveNow)
	if s := RenderScreen(ctx, L, o, 150, 45, 0, "", false); !strings.Contains(s, "paper v2 e3b351de2cad") || strings.Contains(s, "dropped") {
		t.Error("live fixture: the cell")
	}
	ctx, L, o = loaded(t)
	if s := RenderScreen(ctx, L, o, 150, 45, 0, "", false); strings.Contains(s, "paper v") {
		t.Error("r126: a paper cell")
	}
}
