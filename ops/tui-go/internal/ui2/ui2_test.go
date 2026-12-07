package ui2

import (
	"compress/gzip"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
)

var update = flag.Bool("update", false, "rewrite the golden screens")

const fixedNow = 1796662300.0 // 7 Dec 2026 ~10:01 PM PKT: r126's last records

func fixture(t testing.TB) string {
	t.Helper()
	f, err := os.Open("testdata/r126s.jsonl.gz")
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	zr, err := gzip.NewReader(f)
	if err != nil {
		t.Fatal(err)
	}
	data, err := io.ReadAll(zr)
	if err != nil {
		t.Fatal(err)
	}
	p := filepath.Join(t.TempDir(), "dip_ams_r126.jsonl")
	if err := os.WriteFile(p, data, 0o644); err != nil {
		t.Fatal(err)
	}
	old := time.Unix(int64(fixedNow)-7200, 0) // an old copy: "no end record", whatever the clock
	os.Chtimes(p, old, old)
	return p
}

func loaded(t testing.TB) (*core.Ctx, *mon2.Loader, Options) {
	p := fixture(t)
	ctx := mon2.NewCtx(p, "", "", core.NewPrice(59.79, false), false, 3000)
	ctx.FixedNow = fixedNow
	L := mon2.NewLoader(ctx, mon2.Options{CacheDir: "off"})
	L.LoadAll(mon2.Chunk, 0)
	return ctx, L, Options{Golden: true, Sound: "off", Version: "2.0", Extras: mon2.Extras{Normal: 0.49, NormalN: 120, HasNormal: true}}
}

// golden screens: every tab, the detail and the help at a desk, a laptop and a phone size
func TestScreensGolden(t *testing.T) {
	ctx, L, o := loaded(t)
	dir := "testdata/golden"
	pages := []struct {
		name string
		tab  int
		page string
	}{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-filters", 2, ""}, {"4-other", 3, ""}, {"5-log", 4, ""}, {"6-detail", 1, "detail"}, {"7-help", 0, "help"}}
	for _, sz := range [][2]int{{200, 50}, {120, 40}, {80, 30}, {50, 30}} {
		for _, p := range pages {
			name := fmt.Sprintf("%dx%d_%s.txt", sz[0], sz[1], p.name)
			got := RenderScreen(ctx, L, o, sz[0], sz[1], p.tab, p.page, false)
			ls := strings.Split(strings.TrimRight(got, "\n"), "\n")
			if len(ls) != sz[1] {
				t.Errorf("%s: %d lines, want %d", name, len(ls), sz[1])
			}
			for i, l := range ls {
				if w := sw(l); w > sz[0] {
					t.Errorf("%s line %d: %d cells > %d", name, i, w, sz[0])
				}
			}
			gp := filepath.Join(dir, name)
			if *update {
				os.MkdirAll(dir, 0o755)
				if err := os.WriteFile(gp, []byte(got), 0o644); err != nil {
					t.Fatal(err)
				}
				continue
			}
			want, err := os.ReadFile(gp)
			if err != nil {
				t.Fatalf("%s: %v (go test -run TestScreensGolden -update)", name, err)
			}
			if string(want) != got {
				t.Errorf("%s differs from the golden screen", name)
			}
		}
	}
}

// the NOW screen says what the design asks for
func TestNowContent(t *testing.T) {
	ctx, L, o := loaded(t)
	s := RenderScreen(ctx, L, o, 120, 50, 0, "", false)
	v := core.BuildView(ctx, -1)
	for _, want := range []string{"AMS r126", "NET  " + core.Sol(v.Total, true, 3, true) + " ◎", "win ", "(normal 49%)", "kill switch", "profit lock",
		"peak ", "NEEDS YOU", "ARMS", "T2", "RA re-arm", "● LIVE", "◐ LOG", "LAST TRADES", "why"} {
		if !strings.Contains(s, want) {
			t.Errorf("NOW lacks %q", want)
		}
	}
	for _, gone := range []string{"Regular", "IMIT1", "fee tier", "dip43", "Stats"} {
		if strings.Contains(s, gone) {
			t.Errorf("NOW still shows %q", gone)
		}
	}
}

func key(m *Model, k string) {
	var msg tea.KeyPressMsg
	switch k {
	case "enter":
		msg = tea.KeyPressMsg{Code: tea.KeyEnter}
	case "esc":
		msg = tea.KeyPressMsg{Code: tea.KeyEscape}
	case "down":
		msg = tea.KeyPressMsg{Code: tea.KeyDown}
	case "up":
		msg = tea.KeyPressMsg{Code: tea.KeyUp}
	case "tab":
		msg = tea.KeyPressMsg{Code: tea.KeyTab}
	case "backspace":
		msg = tea.KeyPressMsg{Code: tea.KeyBackspace}
	default:
		r := []rune(k)[0]
		msg = tea.KeyPressMsg{Code: r, Text: k}
	}
	m.Update(msg)
}

func TestKeys(t *testing.T) {
	ctx, L, o := loaded(t)
	m := screenModel(ctx, L, o, 160, 45)
	for i, k := range []string{"1", "2", "3", "4", "5"} {
		key(m, k)
		if m.tab != i {
			t.Fatalf("key %s: tab %d", k, m.tab)
		}
	}
	key(m, "tab")
	if m.tab != 0 {
		t.Fatalf("tab wraps: %d", m.tab)
	}
	key(m, "2")
	n := len(m.rows)
	if n < 5 {
		t.Fatalf("trades: %d rows", n)
	}
	key(m, "down")
	key(m, "down")
	if m.tSel != 2 {
		t.Fatalf("down: sel %d", m.tSel)
	}
	key(m, "enter")
	if !m.detail || !strings.Contains(ansiStrip(m.render(160, 45)), "mint     "+m.rows[2].Mint) {
		t.Fatal("enter: no detail of the selected trade")
	}
	key(m, "esc")
	if m.detail {
		t.Fatal("esc: detail still open")
	}
	key(m, "o") // sort by ◎: the largest first
	if sortNames[m.tSort] != "◎" || m.rows[0].Pnl < m.rows[len(m.rows)-1].Pnl {
		t.Fatalf("o: sort %s, first %d last %d", sortNames[m.tSort], m.rows[0].Pnl, m.rows[len(m.rows)-1].Pnl)
	}
	key(m, "O")
	if m.rows[0].Pnl > m.rows[len(m.rows)-1].Pnl {
		t.Fatal("O: not reversed")
	}
	key(m, "f") // wins
	for _, r := range m.rows {
		if r.Pnl <= 0 {
			t.Fatal("f: a loss under wins")
		}
	}
	key(m, "f") // losses
	key(m, "f") // T2
	for _, r := range m.rows {
		if r.Kind != "T2" {
			t.Fatal("f: not T2")
		}
	}
	for m.tFilter != 0 {
		key(m, "f")
	}
	pre := m.board.Trades[0].Mint[:5]
	key(m, "/")
	for _, c := range pre {
		key(m, string(c))
	}
	key(m, "enter")
	if len(m.rows) == 0 || !strings.HasPrefix(m.rows[0].Mint, pre) {
		t.Fatalf("find %s: %d rows", pre, len(m.rows))
	}
	key(m, "esc")
	if m.query != "" {
		t.Fatal("esc keeps the search")
	}
	key(m, "?")
	if !m.showHelp {
		t.Fatal("? no help")
	}
	key(m, "x")
	if m.showHelp {
		t.Fatal("help stays")
	}
	key(m, "5")
	key(m, "f") // the LOG tab's own keys (v1's)
	key(m, "w")
	if s := ansiStrip(m.render(160, 45)); !strings.Contains(s, "LOG ") {
		t.Fatal("LOG tab")
	}
}
