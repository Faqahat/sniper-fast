package ui2

import (
	"bufio"
	"bytes"
	"compress/gzip"
	"encoding/json"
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
	side := (*mon2.SideFiles)(nil).ForRun(raObs(t, p))
	side.StepAll()
	return ctx, L, Options{Golden: true, Sound: "off", Version: "2.0", Side: side, Extras: mon2.Extras{Normal: 0.49, NormalN: 120, HasNormal: true}}
}

// raObs: a SYNTHETIC observatory file next to the fixture (the r126 copy has none): a re-arm window on each live re-arm
// arm's dump (row c filled at 0.65 on two of three, made-up mSOL) and one window live never armed after each of them.
func raObs(t testing.TB, journal string) string {
	t.Helper()
	f, err := os.Open(journal)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var out []string
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 16<<20)
	i := 0
	for sc.Scan() {
		l := sc.Bytes()
		if !bytes.Contains(l, []byte(`"ev":"presend_live_arm"`)) || !bytes.Contains(l, []byte(`"kind":"rearm"`)) {
			continue
		}
		var a struct {
			Mint string `json:"mint"`
			Dump struct {
				Sig string `json:"sig"`
				T   int64  `json:"t"`
			} `json:"dump"`
		}
		if json.Unmarshal(l, &a) != nil || a.Dump.Sig == "" {
			continue
		}
		win := func(sig, mint string, tt int64, fill bool, msol float64) string {
			c := "null"
			if fill {
				c = fmt.Sprintf(`{"px":{"0.40":{"live":%.2f},"0.65":{"live":%.2f},"1.00":{"live":%.2f}}}`, msol*0.6, msol, msol*1.5)
			}
			return fmt.Sprintf(`{"arm":{"t":%d},"dump":{"sig":"%s","t":%d},"ev":"rearm_window","mint":"%s","rows":{"c":{"fill":%s}},"tries":{"n":16,"ok":16}}`,
				tt+3e8, sig, tt, mint, c)
		}
		out = append(out, win(a.Dump.Sig, a.Mint, a.Dump.T, i%3 != 2, float64((i*37)%50-18)))
		out = append(out, win(fmt.Sprintf("synthetic%d", i), "Synth"+a.Mint[:6], a.Dump.T+4e10, i%2 == 0, float64((i*23)%40-15)))
		i++
	}
	p := mon2.ObsPath(journal)
	if err := os.WriteFile(p, []byte(strings.Join(out, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

// golden screens: every tab, the detail and the help at a desk, a laptop and a phone size
func TestScreensGolden(t *testing.T) {
	ctx, L, o := loaded(t)
	dir := "testdata/golden"
	pages := []struct {
		name string
		tab  int
		page string
	}{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-arms", 2, ""}, {"3-arms-ra", 2, "arm:rearm"}, {"3-arms-gd", 2, "arm:gd"}, {"3-arms-mh1", 2, "arm:mh1"}, {"4-filters", 3, ""},
		{"5-other", 4, ""}, {"6-log", 5, ""}, {"7-detail", 1, "detail"}, {"8-help", 0, "help"}}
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

// the NOW screen: v1's Overview look (header, RUN P&L, THIS RUN, RUN, chart, LAST TRADES) with v2's content
func TestNowContent(t *testing.T) {
	ctx, L, o := loaded(t)
	s := RenderScreen(ctx, L, o, 150, 45, 0, "", false)
	for _, want := range []string{"run 126", "1 NOW", "3 ARMS", "6 LOG", "RUN P&L", "SOL", "USD", "per hour", "split", "T2 ", "RA ", "THIS RUN", "Profit", "Loss",
		"from ATH", "RUN ", "WALLET", "kill sw.", "ARMS", "windows", "re-arm", "◐ HM1", "NEEDS YOU", "LANES", "SAFETY", "Run P&L over time",
		"LAST TRADES", "P&L SOL", "client"} {
		if !strings.Contains(s, want) {
			t.Errorf("NOW lacks %q", want)
		}
	}
	for _, gone := range []string{"regular", "REGULAR", "IMIT1", "QUIET & PAPER", "Overview", "Engine", "Stats"} {
		if strings.Contains(s, gone) {
			t.Errorf("NOW still shows %q", gone)
		}
	}
	s200 := RenderScreen(ctx, L, o, 200, 60, 0, "", false)
	if !strings.Contains(s200, "why") || !strings.Contains(s200, "PRE-SEND") || !strings.Contains(s200, "OTHER ARMS") {
		t.Error("200x60: no why column / PRE-SEND / OTHER ARMS")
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
	for i, k := range []string{"1", "2", "3", "4", "5", "6"} {
		key(m, k)
		if m.tab != i {
			t.Fatalf("key %s: tab %d", k, m.tab)
		}
	}
	key(m, "tab")
	if m.tab != 0 {
		t.Fatalf("tab wraps: %d", m.tab)
	}
	key(m, "enter") // NOW: the newest trade's details
	if m.tab != 1 || !m.detail || !strings.Contains(ansiStrip(m.render(160, 45)), "mint     "+m.board.Trades[0].Mint) {
		t.Fatal("NOW enter: not the newest trade's details")
	}
	key(m, "esc")
	if m.detail {
		t.Fatal("esc: detail still open")
	}
	s := ansiStrip(m.render(160, 45))
	if !strings.Contains(s, "TRADES all") || !strings.Contains(s, "DETAIL") {
		t.Fatal("TRADES: v1's header / the DETAIL pane")
	}
	key(m, "down")
	key(m, "down")
	sel := m.kit.Selected()
	if sel == nil || sel.ID != m.board.Trades[2].ID {
		t.Fatalf("down x2: selected %+v", sel)
	}
	key(m, "enter")
	if !m.detail || !strings.Contains(ansiStrip(m.render(160, 45)), "mint     "+sel.Mint) {
		t.Fatal("enter: no detail of the selected trade")
	}
	key(m, "esc")
	key(m, "o") // v1's sort: the next column
	if s := ansiStrip(m.render(160, 45)); !strings.Contains(s, "sort ") {
		t.Fatal("o: no sort label")
	}
	key(m, "f") // v1's filter: pre-send
	if s := ansiStrip(m.render(160, 45)); !strings.Contains(s, "TRADES pre-send") {
		t.Fatal("f: not filtered")
	}
	key(m, "/")
	if !m.kit.Searching() {
		t.Fatal("/: no search")
	}
	key(m, "z")
	key(m, "q") // typed into the search, not quitting
	key(m, "enter")
	if s := ansiStrip(m.render(160, 45)); !strings.Contains(s, "mint zq") {
		t.Fatal("find: no query shown")
	}
	key(m, "?")
	if !m.showHelp {
		t.Fatal("? no help")
	}
	key(m, "x")
	if m.showHelp {
		t.Fatal("help stays")
	}
	// ARMS: select, enter = TRADES with that arm, esc clears the arm
	key(m, "3")
	if m.tab != tabArms || m.kit.ArmsN() < 5 {
		t.Fatalf("ARMS: tab %d arms %d", m.tab, m.kit.ArmsN())
	}
	key(m, "down")
	if m.armSel != 1 {
		t.Fatalf("ARMS down: %d", m.armSel)
	}
	k1, n1 := m.kit.ArmKey(1)
	key(m, "enter")
	if m.tab != tabTrades || m.kit.ArmFilter() != k1 || !strings.Contains(ansiStrip(m.render(160, 45)), "arm "+n1) {
		t.Fatalf("ARMS enter: tab %d filter %q", m.tab, m.kit.ArmFilter())
	}
	if r := m.kit.Selected(); r != nil && r.Arm != k1 {
		t.Fatalf("ARMS enter: a %s trade under %s", r.Arm, k1)
	}
	key(m, "esc")
	if m.kit.ArmFilter() != "" {
		t.Fatal("esc keeps the arm filter")
	}
	key(m, "6")
	key(m, "f") // the LOG tab's own keys (v1's)
	key(m, "w")
	if s := ansiStrip(m.render(160, 45)); !strings.Contains(s, "LOG ") {
		t.Fatal("LOG tab")
	}
}

// the ARMS tab: the list (every arm, live first), the view of the selected arm (cards, chart, limits / stage, recent)
func TestArmsContent(t *testing.T) {
	ctx, L, o := loaded(t)
	s := RenderScreen(ctx, L, o, 150, 45, 2, "", false)
	for _, want := range []string{"3 ARMS", "ARMS", "live", "paper", "money", "▸● T2", "RA", "MH1", "GD", "buys the dip", "● LIVE", "LIVE",
		"PAPER", "fills", "win", "P&L over the run", "━ live", "RECENT FILLS"} {
		if !strings.Contains(s, want) {
			t.Errorf("ARMS (T2) lacks %q", want)
		}
	}
	// T2 / RA: their shadow's paper (row c) next to live: the card, the dashed chart line, the list's paper column
	for _, want := range []string{"PAPER · its shadow", "would fill", "all windows", "armed live", "live filled", "live÷paper", "paper = row c",
		"┅ paper (row c, all windows)"} {
		if !strings.Contains(s, want) {
			t.Errorf("ARMS (T2) lacks %q", want)
		}
	}
	for _, l := range strings.Split(s, "\n") {
		if i := strings.Index(l, "▸● T2"); i >= 0 && len(strings.Fields(l[i:])) > 3 && strings.Fields(l[i:])[3] == "—" {
			t.Errorf("ARMS: T2's paper column is empty: %q", l)
		}
	}
	r := RenderScreen(ctx, L, o, 150, 45, 2, "arm:rearm", false)
	for _, want := range []string{"RA · re-arm", "PAPER · its shadow", "would fill", "armed live", "live filled", "0.65 ◎, live exit"} {
		if !strings.Contains(r, want) {
			t.Errorf("ARMS (RA) lacks %q", want)
		}
	}
	g := RenderScreen(ctx, L, o, 150, 45, 2, "arm:gd", false)
	for _, want := range []string{"GD · grad-dump", "◐ LOG", "PaumpSwap"[0:0] + "PumpSwap", "would", "paper", "STAGE", "events / day", "RECENT PAPER"} {
		if !strings.Contains(g, want) {
			t.Errorf("ARMS (GD) lacks %q", want)
		}
	}
	n := RenderScreen(ctx, L, o, 80, 30, 2, "arm:mh1", false)
	if !strings.Contains(n, "MH1 · mayhem") || !strings.Contains(n, "▸◐ MH1") {
		t.Error("ARMS at 80 columns: no list on top / MH1 view")
	}
	// the money lines: braille, at most 14 cells + the trend glyph, never the block characters, at any width
	for _, w := range []int{60, 80, 150, 200} {
		s := RenderScreen(ctx, L, o, w, 45, 2, "", false)
		rows := 0
		for _, l := range strings.Split(s, "\n") {
			parts := strings.Split(l, "│")
			if !strings.HasPrefix(l, "│") || len(parts) < 2 || !strings.ContainsAny(parts[1], "●◐○▲") {
				continue // the list panel's rows only
			}
			rows++
			if strings.ContainsAny(parts[1], "▁▂▃▄▅▆▇█") {
				t.Fatalf("%d cols: block sparkline: %q", w, parts[1])
			}
			n := 0
			for _, r := range parts[1] {
				if r > 0x2800 && r <= 0x28ff {
					n++
				}
			}
			if n > 14 {
				t.Fatalf("%d cols: a money line of %d cells: %q", w, n, parts[1])
			}
		}
		if rows < 3 {
			t.Fatalf("%d cols: %d list rows", w, rows)
		}
	}
}

// s turns the ARMS list's money lines off and on
func TestArmsSparkToggle(t *testing.T) {
	ctx, L, o := loaded(t)
	m := screenModel(ctx, L, o, 150, 45)
	key(m, "3")
	if s := ansiStrip(m.render(150, 45)); !strings.Contains(s, "paper  money") {
		t.Fatal("no money column by default")
	}
	key(m, "s")
	if s := ansiStrip(m.render(150, 45)); strings.Contains(s, "paper  money") {
		t.Fatal("s: the money column stays")
	}
	key(m, "s")
	if s := ansiStrip(m.render(150, 45)); !strings.Contains(s, "paper  money") {
		t.Fatal("s again: no money column")
	}
}
