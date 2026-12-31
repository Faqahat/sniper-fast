package ui

// dipmon v2 (internal/ui2) shows dipmon v1's Log tab unchanged: this wrapper drives a v1 model that only ever renders
// its Log tab (the same lines, styles, times, f / w / scroll keys). Nothing here changes dipmon v1.

import (
	"dipmon/internal/core"
)

// LogView is v1's Log tab for another app.
type LogView struct{ m *Model }

// NewLogView: the Log tab of ctx's run (the source must be the same one the other app loads).
func NewLogView(ctx *core.Ctx, o Options) *LogView {
	m := New(ctx, o)
	m.tab = 5
	return &LogView{m: m}
}

// SetSize: the terminal size (the page keys scroll by its height).
func (l *LogView) SetSize(w, h int) { l.m.w, l.m.h = w, h }

// SetDark: the terminal's background (the colors follow it like v1's).
func (l *LogView) SetDark(dark bool) {
	l.m.dark = dark
	l.m.th = NewTheme(dark, l.m.opt.NoColor)
	l.m.applyTheme()
}

// View: the tab's body at w x bh (v1's scrLog).
func (l *LogView) View(w, bh int) string { return l.m.scrLog(w, bh) }

// Key: v1's Log tab keys: f / i all or important lines, w wrap, up / down / pgup / pgdown / home / end (and k j b space g G).
func (l *LogView) Key(k string) {
	switch k {
	case "f", "i":
		l.m.logAll = !l.m.logAll
		l.m.logOff = 0
	case "w":
		l.m.logWrap = !l.m.logWrap
	default:
		l.m.scrollKey(k)
	}
}

// Wheel scrolls by d lines (mouse wheel).
func (l *LogView) Wheel(d int) { l.m.scrollBy(d) }

// Theme: v1's theme (dark, colors) for the other app's own screens.
func (l *LogView) Theme() *Theme { return l.m.th }

// SumCache: the run explorer's saved summaries (dipmon v2: one small file per run, keyed by the files' size and mtime).
type SumCache interface {
	Get(r RunEntry) *RunSum // nil = none for these files
	Put(r RunEntry, s *RunSum)
}

// RunKey: the key a run's summary is computed for (its files' size and newest mtime).
func RunKey(r RunEntry) string { return runKey(r) }

// Learn puts an opened run's numbers on the list and into the cache (dipmon v2: the run was just read in full).
func (e *Explorer) Learn(path string, ctx *core.Ctx) {
	runs, _ := e.Runs()
	for _, r := range runs {
		if r.JSONL != path {
			continue
		}
		s := Summarize(ctx)
		s.Key = runKey(r)
		if e.Cache != nil && !(r.Running && s.Status != "ENDED") {
			e.Cache.Put(r, s)
		}
		e.mu.Lock()
		e.sums[r.Tag] = s
		e.mu.Unlock()
	}
}

// SeedCache puts the cached summaries of the listed runs in (a finished run whose files did not change is not read).
func (e *Explorer) SeedCache() int {
	if e.Cache == nil {
		return 0
	}
	runs, _ := e.Runs()
	n := 0
	for _, r := range runs {
		if !r.HasJ {
			continue
		}
		if s := e.Cache.Get(r); s != nil {
			e.mu.Lock()
			if e.sums[r.Tag] == nil {
				e.sums[r.Tag] = s
				n++
			}
			e.mu.Unlock()
		}
	}
	return n
}
