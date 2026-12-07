// Package ui2 is dipmon v2: five tabs (NOW, TRADES, FILTERS, OTHER, LOG) over the same v1 accounting (internal/core),
// loaded lean and resumed from a checkpoint (internal/mon2). The LOG tab is dipmon v1's own (ui.LogView).
package ui2

import (
	"fmt"
	"os"
	"sort"
	"strings"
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

	// TRADES
	tSel, tTop int
	tSort      int
	tAsc       bool
	tFilter    int
	query      string
	searching  bool
	detail     bool
	rows       []mon2.TradeRow
	// scroll of the other tabs
	scroll map[int]int

	showHelp  bool
	mouseOn   bool
	flash     string
	flashAt   time.Time
	lastBell  time.Time
	screen    bool
	nowFn     func() time.Time
	loadStart time.Time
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
	m.logv = ui.NewLogView(ctx, ui.Options{Interval: o.Interval, NoColor: o.NoColor, ASCII: o.ASCII, NoLinks: o.NoLinks, Golden: o.Golden, NoAnim: true, Sound: "off"})
	m.th = ui.NewTheme(true, o.NoColor)
	return m
}

func (m *Model) now() time.Time { return m.nowFn() }

// Init starts the load.
func (m *Model) Init() tea.Cmd {
	cmds := []tea.Cmd{tea.RequestBackgroundColor}
	if !m.ctx.Src.Loaded {
		m.loading = true
		m.loadStart = m.now()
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
	done := m.L.LoadStep(mon2.Chunk)
	if done {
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
	m.builtVer = m.ctx.Src.Model.Version
	m.builtAt = m.now()
	m.rows = m.tradeRows()
}

func (m *Model) onData() tea.Cmd {
	src := m.ctx.Src
	m.L.Tick()
	if !src.Loaded { // replaced / truncated: load again
		m.loading, m.began = true, true
		m.loadStart = m.now()
		return func() tea.Msg { return loadMsg{} }
	}
	m.ctx.Engine.Sample()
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
	case tea.BackgroundColorMsg:
		m.dark = msg.IsDark()
		m.th = ui.NewTheme(m.dark, m.opt.NoColor)
		m.logv.SetDark(m.dark)
	case loadMsg:
		return m, m.loadStep()
	case dataMsg:
		if msg.gen != m.dataGen {
			return m, nil
		}
		return m, m.onData()
	case tea.KeyPressMsg:
		return m, m.onKey(msg)
	case tea.MouseClickMsg:
		mm := msg.Mouse()
		if mm.Button == tea.MouseLeft && mm.Y == 1 {
			x := 1
			for i, n := range tabNames {
				wd := len(fmt.Sprintf(" %d %s ", i+1, n)) + 1
				if mm.X >= x && mm.X < x+wd {
					m.tab, m.detail = i, false
				}
				x += wd
			}
		}
	case tea.MouseWheelMsg:
		d := 3
		if msg.Mouse().Button == tea.MouseWheelUp {
			d = -3
		}
		switch m.tab {
		case 1:
			m.moveSel(d / 3)
		case 4:
			m.logv.Wheel(d)
		default:
			m.scroll[m.tab] = max(0, m.scroll[m.tab]+d)
		}
	}
	return m, nil
}

func (m *Model) page() int { return max(1, m.h-10) }

func (m *Model) onKey(msg tea.KeyPressMsg) tea.Cmd {
	k := msg.String()
	if m.searching {
		switch k {
		case "esc":
			m.searching, m.query = false, ""
		case "enter":
			m.searching = false
		case "backspace":
			if r := []rune(m.query); len(r) > 0 {
				m.query = string(r[:len(r)-1])
			}
		case "ctrl+c":
			return tea.Quit
		default:
			if t := msg.Text; t != "" && len([]rune(m.query)) < 44 {
				m.query += t
			}
		}
		m.tSel, m.tTop = 0, 0
		m.rows = m.tradeRows()
		return nil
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
	if m.tab == 4 { // LOG: v1's keys
		m.logv.Key(k)
		return nil
	}
	if m.tab == 1 {
		return m.tradesKey(k)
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
	case "enter":
		if m.tab == 0 { // NOW: enter opens the newest trade's details
			m.tab, m.tSel, m.tTop, m.detail = 1, 0, 0, len(m.rows) > 0
		}
	}
	return nil
}

func (m *Model) say(s string) { m.flash, m.flashAt = s, m.now() }

var sortNames = []string{"time", "◎", "%", "arm", "lane", "tx behind", "whale net"}
var filterNames = []string{"all", "wins", "losses", "T2", "RA", "other arms", "flagged"}

func (m *Model) tradesKey(k string) tea.Cmd {
	switch k {
	case "up", "k":
		m.moveSel(-1)
	case "down", "j":
		m.moveSel(1)
	case "pgup", "b":
		m.moveSel(-m.page())
	case "pgdown", "space":
		m.moveSel(m.page())
	case "home", "g":
		m.tSel = 0
	case "end", "G":
		m.tSel = max(0, len(m.rows)-1)
	case "enter":
		if len(m.rows) > 0 {
			m.detail = !m.detail
		}
	case "esc":
		if m.detail {
			m.detail = false
		} else if m.query != "" {
			m.query = ""
			m.rows = m.tradeRows()
		}
	case "o":
		m.tSort, m.tAsc = (m.tSort+1)%len(sortNames), false
		m.rows = m.tradeRows()
		m.tSel, m.tTop = 0, 0
	case "O":
		m.tAsc = !m.tAsc
		m.rows = m.tradeRows()
		m.tSel, m.tTop = 0, 0
	case "f":
		m.tFilter = (m.tFilter + 1) % len(filterNames)
		m.rows = m.tradeRows()
		m.tSel, m.tTop = 0, 0
	case "/":
		m.searching, m.detail = true, false
	case "c", "y":
		if r := m.selRow(); r != nil {
			m.say("copied " + core.Short(r.Mint, 8) + "…")
			return tea.SetClipboard(r.Mint)
		}
	}
	return nil
}

func (m *Model) moveSel(d int) {
	m.tSel = max(0, min(len(m.rows)-1, m.tSel+d))
}

func (m *Model) selRow() *mon2.TradeRow {
	if len(m.rows) == 0 {
		return nil
	}
	return &m.rows[max(0, min(m.tSel, len(m.rows)-1))]
}

// tradeRows: the board's trades through the filter, the search and the sort.
func (m *Model) tradeRows() []mon2.TradeRow {
	if m.board == nil {
		return nil
	}
	q := strings.ToLower(strings.Trim(m.query, "%"))
	var out []mon2.TradeRow
	for _, r := range m.board.Trades {
		if q != "" && !strings.Contains(strings.ToLower(r.Mint), q) {
			continue
		}
		switch filterNames[m.tFilter] {
		case "wins":
			if !r.HasPnl || r.Pnl <= 0 {
				continue
			}
		case "losses":
			if !r.HasPnl || r.Pnl >= 0 {
				continue
			}
		case "T2", "RA":
			if r.Kind != filterNames[m.tFilter] {
				continue
			}
		case "other arms":
			if r.Kind == "T2" || r.Kind == "RA" {
				continue
			}
		case "flagged":
			if len(r.Flags) == 0 {
				continue
			}
		}
		out = append(out, r)
	}
	key := func(r mon2.TradeRow) float64 {
		switch sortNames[m.tSort] {
		case "◎":
			return float64(r.Pnl)
		case "%":
			return r.Pct
		case "tx behind":
			return float64(r.TxBehind)
		case "whale net":
			return r.WhSum
		}
		return float64(r.T)
	}
	skey := func(r mon2.TradeRow) string {
		switch sortNames[m.tSort] {
		case "arm":
			return r.Kind
		case "lane":
			return r.Lane
		}
		return ""
	}
	sort.SliceStable(out, func(i, j int) bool {
		a, b := out[i], out[j]
		if s1, s2 := skey(a), skey(b); s1 != s2 {
			if m.tAsc {
				return s1 > s2
			}
			return s1 < s2
		}
		ka, kb := key(a), key(b)
		if m.tAsc {
			return ka < kb
		}
		return ka > kb
	})
	return out
}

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
		return "dipmon v2 · " + run
	}
	return fmt.Sprintf("dipmon v2 · %s · %s SOL", run, sol(m.board.NET))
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
