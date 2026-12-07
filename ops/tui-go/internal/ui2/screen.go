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

// RenderScreen renders tab (0-4) once at w x h; page "help" | "detail" (the newest trade's details) | "loading".
func RenderScreen(ctx *core.Ctx, L *mon2.Loader, o Options, w, h, tab int, page string, keepANSI bool) string {
	m := screenModel(ctx, L, o, w, h)
	m.tab = max(0, min(len(tabNames)-1, tab))
	switch page {
	case "help":
		m.showHelp = true
	case "detail":
		m.tab, m.detail = 1, len(m.rows) > 0
	case "loading":
		m.loading = true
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
	}{{"1-now", 0, ""}, {"2-trades", 1, ""}, {"3-filters", 2, ""}, {"4-other", 3, ""}, {"5-log", 4, ""}, {"6-detail", 1, "detail"}, {"7-help", 0, "help"}}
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
	m := screenModel(ctx, L, o, 110, 60)
	if b != nil {
		m.board = b
		m.rows = m.tradeRows()
	}
	var ls []string
	ls = append(ls, ansi.Strip(m.header(110)), "")
	ls = append(ls, m.now0(110)...)
	ls = append(ls, "", " FILTERS")
	ls = append(ls, m.filters(110)...)
	ls = append(ls, "", " OTHER")
	ls = append(ls, m.other(110)...)
	return plain(strings.Join(ls, "\n"), false)
}
