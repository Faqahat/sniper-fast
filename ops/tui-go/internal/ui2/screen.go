package ui2

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/charmbracelet/x/ansi"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
)

// screenModel: a model for one off-screen render (the run is loaded).
func screenModel(ctx *core.Ctx, L *mon2.Loader, o Options, w, h int) *Model {
	if o.Golden {
		ctx.Sys = &core.SysInfo{Path: "/", Disk: 42, HasDisk: true, Load: [3]float64{0.5, 0.4, 0.3}, HasLoad: true,
			MemUsed: 1 << 30, MemTotal: 2 << 30, NCPU: 2, OwnCPU: 0.1, HasOwn: true, OwnRSS: 30 << 20, Frozen: true}
	}
	m := New(ctx, L, o)
	m.screen = true
	m.w, m.h = w, h
	m.logv.SetSize(w, h)
	m.kit.SetSize(w, h)
	m.kit.SetScreen(true)
	if ctx.FixedNow != 0 {
		fixed := time.Unix(0, int64(ctx.FixedNow*1e9))
		m.nowFn = func() time.Time { return fixed }
	}
	m.afterLoad()
	return m
}

func plain(s string, keepANSI bool) string {
	if !keepANSI {
		s = ansi.Strip(s)
	}
	ls := strings.Split(s, "\n")
	for i, l := range ls {
		ls[i] = strings.TrimRight(l, " ")
	}
	return strings.Join(ls, "\n") + "\n"
}

// RenderScreen renders tab (0-5) once at w x h; page "help" | "detail" (the newest trade's details) | "loading" | "arm:KEY"
// (ARMS with that arm selected); a "+old" suffix: the p key pressed (dip70: the old paper in place of the new).
func RenderScreen(ctx *core.Ctx, L *mon2.Loader, o Options, w, h, tab int, page string, keepANSI bool) string {
	m := screenModel(ctx, L, o, w, h)
	m.tab = max(0, min(len(tabNames)-1, tab))
	if p := strings.TrimSuffix(page, "+old"); p != page {
		m.kit.TogglePaper()
		page = p
	}
	switch page {
	case "help":
		m.showHelp = true
	case "detail":
		m.tab, m.detail = tabTrades, m.kit.SelectNewest()
	case "loading":
		m.loading = true
	}
	if k := strings.TrimPrefix(page, "arm:"); k != page { // ARMS with this arm selected
		m.tab = tabArms
		for i := 0; i < m.kit.ArmsN(); i++ {
			if key, _ := m.kit.ArmKey(i); key == k {
				m.armSel = i
			}
		}
	}
	return plain(m.render(w, h), keepANSI)
}

// DumpScreens writes every tab (and help, a trade's details) at each size into dir.
func DumpScreens(ctx *core.Ctx, L *mon2.Loader, o Options, dir string, sizes [][2]int, keepANSI bool) ([]string, error) {
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return nil, err
	}
	ext := ".txt"
	if keepANSI {
		ext = ".ans"
	}
	pages := []struct {
		name string
		tab  int
		page string
	}{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-arms", 2, ""}, {"4-filters", 3, ""}, {"5-other", 4, ""}, {"6-log", 5, ""}, {"7-detail", 1, "detail"},
		{"8-help", 0, "help"}, {"3-arms-ra", 2, "arm:rearm"}, {"3-arms-gd", 2, "arm:gd"}, {"3-arms-mh1", 2, "arm:mh1"}}
	if m := screenModel(ctx, L, o, 120, 40); m.board != nil { // dip69: ARMS with SCH selected, when the run has it (REGULAR too)
		for i := 0; i < m.kit.ArmsN(); i++ {
			if k, _ := m.kit.ArmKey(i); k == "sch" || k == "reg" {
				pages = append(pages, struct {
					name string
					tab  int
					page string
				}{"3-arms-" + k, 2, "arm:" + k})
			}
		}
		if m.kit.HasPaper70() { // dip70: ARMS with the old paper (p), when the run has the new one
			pages = append(pages, struct {
				name string
				tab  int
				page string
			}{"3-arms-oldpaper", 2, "+old"})
		}
	}
	var out []string
	for _, sz := range sizes {
		for _, p := range pages {
			f := filepath.Join(dir, fmt.Sprintf("%dx%d_%s%s", sz[0], sz[1], p.name, ext))
			if err := os.WriteFile(f, []byte(RenderScreen(ctx, L, o, sz[0], sz[1], p.tab, p.page, keepANSI)), 0o644); err != nil {
				return out, err
			}
			out = append(out, f)
		}
	}
	return out, nil
}

// SnapshotText: NOW, FILTERS and OTHER as plain text (110 columns, every line), for --snapshot.
func SnapshotText(ctx *core.Ctx, L *mon2.Loader, o Options, b *mon2.Board) string {
	m := screenModel(ctx, L, o, 150, 60)
	if b != nil {
		m.board = b
		m.kit.Update(m.view, b)
	}
	var ls []string
	ls = append(ls, m.render(150, 60))
	m.tab = tabArms
	ls = append(ls, m.render(150, 60))
	ls = append(ls, m.kit.Filters(150)...)
	ls = append(ls, m.kit.Other(150)...)
	return plain(strings.Join(ls, "\n"), false)
}
