// Package ui2 is dipmon v2: five tabs (NOW, TRADES, FILTERS, OTHER, LOG) in dipmon v1's look (the REWIND header, the
// boxed panels, the big NET digits, the chart, the trades table: ui.V2 draws them with v1's own code) over the same v1
// accounting (internal/core), loaded lean and resumed from a checkpoint (internal/mon2). LOG is v1's own tab.
package ui2

import (
	"fmt"
	"os"
	"time"

	tea "charm.land/bubbletea/v2"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
	"dipmon/internal/ui"
)

// Options: the UI's settings.
type Options struct {
	Interval, LoadDuty float64
	NoColor, ASCII     bool
	Mouse, NoLinks     bool
	Golden             bool   // tests: fixed probes
	Sound              string // all | off
	Version            string
	Extras             mon2.Extras
	Side               *mon2.SideFiles // optional FRA / FLASH / payout files, followed live
}

var tabNames = []string{"NOW", "TRADES", "FILTERS", "OTHER", "LOG"}

type (
	loadMsg struct{}
	dataMsg struct{ gen int }
)

// Model is the Bubble Tea model.
type Model struct {
	ctx  *core.Ctx
	L    *mon2.Loader
	opt  Options
	kit  *ui.V2 // v1's look: header, panels, NOW, TRADES, FILTERS, OTHER
	th   *ui.Theme
	g    glyphs
	dark bool
	logv *ui.LogView

	w, h    int
	tab     int
	loading bool
	began   bool

	view     *core.View
	board    *mon2.Board
	builtVer int
	builtAt  time.Time
	evSeen   int64
	dataGen  int

	detail   bool        // TRADES: the selected trade's full details
	scroll   map[int]int // FILTERS / OTHER
	showHelp bool
	mouseOn  bool
	flash    string
	flashAt  time.Time
	lastBell time.Time
	screen   bool
	nowFn    func() time.Time
}

// New: the model of a run whose loader is wired (the load starts in Init).
func New(ctx *core.Ctx, L *mon2.Loader, o Options) *Model {
	if o.Interval <= 0 {
		o.Interval = 1
	}
	m := &Model{ctx: ctx, L: L, opt: o, dark: true, scroll: map[int]int{}, mouseOn: o.Mouse, nowFn: time.Now}
	m.g = uniG
	if o.ASCII || core.G.ASCII {
		m.g = ascG
	}
	uo := ui.Options{Interval: o.Interval, NoColor: o.NoColor, ASCII: o.ASCII, NoLinks: o.NoLinks, Golden: o.Golden, NoAnim: true, Sound: "off", Version: o.Version}
	m.logv = ui.NewLogView(ctx, uo)
	m.kit = ui.NewV2(ctx, uo)
	m.th = m.kit.Theme()
	return m
}

func (m *Model) now() time.Time { return m.nowFn() }

// Init starts the load.
func (m *Model) Init() tea.Cmd {
	cmds := []tea.Cmd{tea.RequestBackgroundColor}
	if !m.ctx.Src.Loaded {
		m.loading = true
		cmds = append(cmds, func() tea.Msg { return loadMsg{} })
	} else {
		m.afterLoad()
		cmds = append(cmds, m.dataTick(m.opt.Interval))
	}
	return tea.Batch(cmds...)
}

func (m *Model) dataTick(sec float64) tea.Cmd {
	m.dataGen++
	g := m.dataGen
	return tea.Tick(time.Duration(sec*float64(time.Second)), func(time.Time) tea.Msg { return dataMsg{gen: g} })
}

func (m *Model) loadStep() tea.Cmd {
	if !m.began {
		m.began = true
		m.L.Begin()
	}
	t0 := time.Now()
	if m.L.LoadStep(mon2.Chunk) {
		m.afterLoad()
		return m.dataTick(m.opt.Interval)
	}
	d := time.Duration(float64(time.Since(t0)) * m.opt.LoadDuty)
	if d < time.Millisecond {
		d = time.Millisecond
	}
	return tea.Tick(d, func(time.Time) tea.Msg { return loadMsg{} })
}

func (m *Model) afterLoad() {
	m.loading = false
	m.ctx.Src.Loaded = true
	m.ctx.Engine.Sample()
	m.ctx.Sys.Sample(true)
	m.rebuild()
	m.evSeen = m.ctx.Src.Model.EventSeq
}

func (m *Model) rebuild() {
	m.view = core.BuildView(m.ctx, -1)
	x := m.opt.Extras
	if m.opt.Side != nil {
		m.opt.Side.Step()
		x.FRA, x.FRAName = m.opt.Side.FRA, m.opt.Side.FRAName
	}
	x.NowS = m.view.NowNS() / 1e9
	m.board = mon2.Build(m.ctx, m.view, m.L.Acc, x)
	m.kit.Update(m.view, m.board)
	m.builtVer = m.ctx.Src.Model.Version
	m.builtAt = m.now()
}

func (m *Model) onData() tea.Cmd {
	src := m.ctx.Src
	m.L.Tick()
	if !src.Loaded { // replaced / truncated: load again
		m.loading, m.began = true, true
		return func() tea.Msg { return loadMsg{} }
	}
	m.ctx.Engine.Sample()
	m.ctx.Sys.Sample(false)
	var cmds []tea.Cmd
	if src.Model.Version != m.builtVer || m.now().Sub(m.builtAt) >= 5*time.Second {
		m.rebuild()
	}
	if M := src.Model; M.EventSeq > m.evSeen {
		m.evSeen = M.EventSeq
		if m.opt.Sound != "off" && m.now().Sub(m.lastBell) >= 2*time.Second {
			m.lastBell = m.now()
			cmds = append(cmds, tea.Raw("\a"))
		}
	}
	next := m.opt.Interval
	if src.Pending() {
		next = 0.05
	}
	cmds = append(cmds, m.dataTick(next))
	return tea.Batch(cmds...)
}

// Update handles every message.
func (m *Model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case tea.WindowSizeMsg:
		m.w, m.h = msg.Width, msg.Height
		m.logv.SetSize(msg.Width, msg.Height)
		m.kit.SetSize(msg.Width, msg.Height)
	case tea.BackgroundColorMsg:
		m.dark = msg.IsDark()
		m.logv.SetDark(m.dark)
		m.kit.SetDark(m.dark)
		m.th = m.kit.Theme()
	case loadMsg:
		return m, m.loadStep()
	case dataMsg:
		if msg.gen != m.dataGen {
			return m, nil
		}
		return m, m.onData()
	case tea.KeyPressMsg:
		return m, m.onKey(msg)
	case tea.MouseWheelMsg:
		d := 3
		if msg.Mouse().Button == tea.MouseWheelUp {
			d = -3
		}
		switch m.tab {
		case 1:
			m.kit.TradesWheel(d / 3)
		case 4:
			m.logv.Wheel(d)
		default:
			m.scroll[m.tab] = max(0, m.scroll[m.tab]+d)
		}
	}
	return m, nil
}

func (m *Model) page() int { return max(1, m.h-10) }

// tradesKeys: the keys TRADES passes to v1's Trades tab (select, sort, filter, skips, flagged-by, find, copy, $ / SOL).
var tradesKeys = map[string]bool{"up": true, "down": true, "k": true, "j": true, "pgup": true, "pgdown": true, "b": true, "space": true,
	"home": true, "end": true, "g": true, "G": true, "o": true, "O": true, "f": true, "i": true, "t": true, "x": true, "/": true,
	"c": true, "y": true, "u": true}

func (m *Model) onKey(msg tea.KeyPressMsg) tea.Cmd {
	k := msg.String()
	if m.tab == 1 && m.kit.Searching() && !m.loading { // v1's mint search takes every key
		if k == "ctrl+c" {
			return tea.Quit
		}
		return m.kit.TradesKey(msg)
	}
	if k == "q" || k == "ctrl+c" {
		return tea.Quit
	}
	if m.showHelp {
		m.showHelp = false
		return nil
	}
	if m.loading {
		return nil
	}
	switch k {
	case "?":
		m.showHelp = true
		return nil
	case "1", "2", "3", "4", "5":
		m.tab, m.detail = int(k[0]-'1'), false
		return nil
	case "tab":
		m.tab, m.detail = (m.tab+1)%len(tabNames), false
		return nil
	case "shift+tab":
		m.tab, m.detail = (m.tab+len(tabNames)-1)%len(tabNames), false
		return nil
	case "M":
		m.mouseOn = !m.mouseOn
		if m.mouseOn {
			m.say("mouse on (M: off to select text)")
		} else {
			m.say("mouse off: select text / click links")
		}
		return nil
	}
	switch m.tab {
	case 4: // LOG: v1's keys
		m.logv.Key(k)
		return nil
	case 1:
		switch k {
		case "enter":
			if m.kit.Selected() != nil {
				m.detail = !m.detail
			}
			return nil
		case "esc":
			if m.detail {
				m.detail = false
				return nil
			}
		}
		if tradesKeys[k] {
			return m.kit.TradesKey(msg)
		}
		return nil
	case 0:
		if k == "enter" { // NOW: the newest trade's details
			m.tab = 1
			m.detail = m.kit.SelectNewest()
			return nil
		}
		if m.w >= 70 { // NOW fits the screen (phones scroll it)
			return nil
		}
	}
	switch k {
	case "up", "k":
		m.scroll[m.tab] = max(0, m.scroll[m.tab]-1)
	case "down", "j":
		m.scroll[m.tab]++
	case "pgup", "b":
		m.scroll[m.tab] = max(0, m.scroll[m.tab]-m.page())
	case "pgdown", "space":
		m.scroll[m.tab] += m.page()
	case "home", "g":
		m.scroll[m.tab] = 0
	case "end", "G":
		m.scroll[m.tab] = 1 << 20
	}
	return nil
}

func (m *Model) say(s string) { m.flash, m.flashAt = s, m.now() }

// View renders the screen.
func (m *Model) View() tea.View {
	w, h := m.w, m.h
	if w <= 0 || h <= 0 {
		w, h = 80, 24
	}
	v := tea.NewView(m.render(w, h))
	v.AltScreen = true
	if m.mouseOn {
		v.MouseMode = tea.MouseModeCellMotion
	}
	v.WindowTitle = m.title()
	return v
}

func (m *Model) title() string {
	src := m.ctx.Src
	run := "run"
	if src.HasRun {
		run = fmt.Sprintf("%s r%d", src.Region, src.Run)
	}
	if m.board == nil {
		return "REWIND v2 · " + run
	}
	return fmt.Sprintf("REWIND v2 · %s · %s SOL", run, sol(m.board.NET))
}

// Run: the interactive monitor until q; the checkpoint is saved on the way out.
func Run(ctx *core.Ctx, L *mon2.Loader, o Options) int {
	if ctx.Price != nil {
		ctx.Price.OnChange = nil
	}
	m := New(ctx, L, o)
	p := tea.NewProgram(m, tea.WithFPS(15))
	if _, err := p.Run(); err != nil {
		fmt.Fprintln(os.Stderr, "dipmon-v2:", err)
		return 1
	}
	if ctx.Src.Loaded {
		L.Close()
	}
	return 0
}
