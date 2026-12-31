package ui

// dipmon v2's pages in dipmon v1's look (owner 8 Dec: "keep that design overall with updated info"): a v1 model whose
// view is the one dipmon v2 built draws the REWIND header, the boxed panels, the big NET digits, the card, the RUN
// panel, the P&L chart and the trades table exactly as v1; only the content that changed is new (the ARMS strip in
// place of LIVE, NEEDS YOU / LANES / SAFETY / PRE-SEND in place of the config blocks, the split T2 / RA, a "why" column,
// the DETAIL pane, the FILTERS groups with the new names, OTHER in panels). Only dipmon v2 (internal/ui2) calls this
// file; dipmon v1 never does, so v1's screens are unchanged.

import (
	"fmt"
	"strings"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"
	"charm.land/lipgloss/v2/table"
	"github.com/charmbracelet/x/ansi"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
)

// V2 drives a v1 model for dipmon v2's pages.
type V2 struct {
	m        *Model
	b        *mon2.Board
	rows     map[int]*mon2.TradeRow // the board's trades by trade ID
	armKey   string                 // TRADES: only this arm's positions (the ARMS tab's enter)
	armName  string
	noSpark  bool // ARMS: the list without its money lines (s)
	oldPaper bool // ARMS: the old paper (shadow row c, RA obs, the arms' paper records) in place of dip70's new paper (p)
	short    bool // ARMS: the SCH view on a short screen (compact cards)
}

// NewV2: the page renderer of ctx's run (the same context dipmon v2 loads).
func NewV2(ctx *core.Ctx, o Options) *V2 {
	o.NoAnim = true
	m := New(ctx, o)
	m.tab = 0
	m.tagAlias = mon2.TagAlias // one PF2 row on ARMS: its trades read PF2 too
	return &V2{m: m, rows: map[int]*mon2.TradeRow{}}
}

// SetSize: the terminal size.
func (x *V2) SetSize(w, h int) {
	x.m.w, x.m.h = w, h
	x.m.helpM.SetWidth(w)
}

// SetDark: the terminal's background.
func (x *V2) SetDark(dark bool) {
	x.m.dark = dark
	x.m.th = NewTheme(dark, x.m.opt.NoColor)
	x.m.applyTheme()
	x.m.chartKey, x.m.trKey, x.m.bodyK = "", "", ""
	x.m.cfgCache = map[string]cfgCached{}
	x.m.barCache = map[string]string{}
}

// Theme: the colors in use.
func (x *V2) Theme() *Theme { return x.m.th }

// SetScreen: an off-screen render (tests, screenshots): no live-only effects.
func (x *V2) SetScreen(on bool) { x.m.screenMode = on }

// Update: the view and the board of this refresh (the same view dipmon v2 built; nothing is computed twice).
func (x *V2) Update(v *core.View, b *mon2.Board) {
	m := x.m
	x.b = b
	v = x.poolView(v)
	m.view = v
	m.runSer = v.PnL()
	m.loading = false
	m.heroAdd = 0
	if b.HasPools { // the digits show the whole wallet: NET + the pools' own book
		m.heroAdd = b.Pools
	}
	m.heroPos, m.heroTarget, m.heroInit = float64(m.heroTotal())/core.LAM, float64(m.heroTotal())/core.LAM, true
	x.b = b
	if b.Tags != nil { // (this run's: BOTH for the engine's SR1)
		m.tagAlias = b.Tags
	}
	x.rows = map[int]*mon2.TradeRow{}
	for i := range b.Trades {
		x.rows[b.Trades[i].ID] = &b.Trades[i]
	}
}

// poolView: the view with MARKHOR POOLS' positions among its trades (a copy: TRADES and LAST TRADES list them; NET, the card, the
// chart and the counts are the sessions' and do not see them).
func (x *V2) poolView(v *core.View) *core.View {
	var add []*core.Trade
	for _, r := range x.b.Trades {
		if !r.Pool {
			continue
		}
		tr := &core.Trade{ID: r.ID, Kind: "PS", PSKind: r.Arm, T: r.T, Mint: r.Mint, Spend: core.IntNum(r.Spend), SolIn: core.IntNum(r.Spend), Pnl: r.Pnl, HasPnl: r.HasPnl,
			PExit: r.Exit, HasPExit: r.Exit != "", Client: "pool"}
		if r.HasPnl {
			tr.Slots = core.IntNum(r.Held)
		}
		add = append(add, tr)
	}
	if len(add) == 0 {
		return v
	}
	c := *v
	c.Trades = append(append(make([]*core.Trade, 0, len(v.Trades)+len(add)), v.Trades...), add...)
	return &c
}

// Row: the board's row of a trade (nil = none).
func (x *V2) Row(id int) *mon2.TradeRow { return x.rows[id] }

// Header: v1's REWIND header (and its line of the states that block new buys).
func (x *V2) Header(w, h int) string {
	head := x.m.header(w, h)
	if bl := x.m.blocksLine(w); bl != "" {
		head += "\n" + bl
	}
	return head
}

// TabBar: v1's tab bar with dipmon v2's tabs.
func (x *V2) TabBar(w int, names []string, active int, detail bool) string {
	m := x.m
	t := m.th
	var b strings.Builder
	b.WriteString(" ")
	for i, n := range names {
		label := fmt.Sprintf(" %d %s ", i+1, n)
		if w < 64 && i != active {
			label = fmt.Sprintf(" %d ", i+1)
		}
		st := t.TabOff
		if i == active && !detail {
			st = t.TabOn
		} else if i == active {
			st = t.Acc
		}
		b.WriteString(st.Render(label))
		if i < len(names)-1 {
			b.WriteString(" ")
		}
	}
	right := ""
	if v := m.view; v != nil && v.NSess > 1 {
		right = t.Acc.Render(fmt.Sprintf("%d sessions", v.NSess))
	}
	if cell := x.paperCell(w - ansi.StringWidth(b.String()) - ansi.StringWidth(right) - 4); cell != "" { // dip70: the model in use
		if right != "" {
			right += "  "
		}
		right += cell
	}
	return lr(b.String(), right+" ", w)
}

// Footer: v1's two footer lines: the alerts strip, then the keys (key / what pairs) with a note on the right.
func (x *V2) Footer(w int, keys [][2]string, note, sound string, interval float64) string {
	m := x.m
	t := m.th
	v := m.view
	var al string
	if len(v.Alerts) == 0 {
		al = t.Good.Render(m.g("✓ ", "ok ")) + t.Lbl.Render("all clear")
	} else {
		var parts []string
		used, shown := 0, 0
		for _, a := range v.Alerts {
			sym, st := m.g("▲", "^"), t.Warn
			switch a.Level {
			case "bad":
				st = t.Bad
			case "end":
				sym, st = m.g("◆", "+"), t.Acc
			}
			text := a.Text
			if a.Level == "end" {
				text = to12End(text, v)
			}
			seg := st.Render(sym + " " + text)
			sw := ansi.StringWidth(seg)
			if shown > 0 && used+3+sw > w-6 {
				break
			}
			parts = append(parts, seg)
			used += sw + 3
			shown++
		}
		al = strings.Join(parts, "   ")
		if shown < len(v.Alerts) {
			al += t.Lbl.Render(fmt.Sprintf("  +%d", len(v.Alerts)-shown))
		}
	}
	al = " " + cut(al, w-2)
	sep := t.Dim.Render(m.g(" · ", " | "))
	var ks []string
	for _, k := range keys {
		ks = append(ks, t.Key.Render(k[0])+" "+t.KeyDesc.Render(k[1]))
	}
	snd := "♪ " + sound
	if sound == "off" {
		snd = m.g("♪ off", "- off")
	}
	if m.ascii && sound != "off" {
		snd = "~ " + sound
	}
	ri := ""
	if note != "" {
		ri = note + "  "
	}
	ri += t.Lbl.Render(snd + "  " + core.G0(interval) + "s")
	kb := strings.Join(ks, sep)
	if ansi.StringWidth(kb)+ansi.StringWidth(ri)+3 > w {
		for len(ks) > 1 && ansi.StringWidth(strings.Join(ks, sep))+ansi.StringWidth(ri)+3 > w {
			ks = ks[:len(ks)-1]
		}
		kb = strings.Join(ks, sep)
	}
	return fitLine(al, w) + "\n" + lr(" "+cut(kb, max(10, w-ansi.StringWidth(ri)-3)), ri+" ", w)
}

// Splash: v1's loading screen (the logo, the progress of the load).
func (x *V2) Splash(w, h int, total int64) string {
	m := x.m
	m.loading = true
	m.loadTotal = max(1, total)
	s := m.splash(w, h)
	m.loading = false
	if m.ascii {
		return asciiFold(s)
	}
	return s
}

// Fold: --ascii's fold of v1's box glyphs (a frame of dipmon v2's own pages).
func (x *V2) Fold(s string) string {
	if x.m.ascii {
		return asciiFold(s)
	}
	return s
}

// Panel / Rule / SubRule / KV: v1's boxes, rules and label-value lines for dipmon v2's own pages.
func (x *V2) Panel(title, right, body string, w, h int) string {
	return x.m.panel(title, right, body, w, h)
}
func (x *V2) Rule(title, right string, w int) string       { return x.m.rule(title, right, w) }
func (x *V2) SubRule(title string, w int) string           { return x.m.subRule(title, w) }
func (x *V2) KV(label string, lw int, value string) string { return x.m.kv(label, lw, value) }
func (x *V2) G(uni, asc string) string                     { return x.m.g(uni, asc) }

// HCat lays blocks side by side (v1's).
func HCat(gap int, blocks ...string) string { return hcat(gap, blocks...) }

// Block pads / cuts s to w x h (v1's).
func Block(s string, w, h int) string { return block(s, w, h) }

// ------------------------------------------------------------------------------------------------- NOW

// Now: v1's Overview with dipmon v2's content.
func (x *V2) Now(w, bh int) string {
	if w < 70 {
		return x.nowNarrow(w, bh)
	}
	if w < 120 {
		return x.nowMedium(w, bh)
	}
	return x.nowWide(w, bh)
}

// heroExtra: per hour and the split T2 / RA (the hero's lines under the numerals; no regular).
func (x *V2) heroExtra(cw int) []string {
	m := x.m
	t := m.th
	v := m.view
	ph := int64(0)
	if v.HasPerHour {
		ph = int64(v.PerHour)
	}
	var out []string
	if b := x.b; b.HasPools { // MARKHOR POOLS: the digits above are the whole wallet (NET + the pools' own book); this line says its two parts
		s := t.Money(b.NET, true, false).Render(core.Sol(b.NET, true, 4, true)) + t.Lbl.Render("  pools ") + t.Money(b.Pools, true, false).Render(core.Sol(b.Pools, true, 4, true))
		out = append(out, cut(m.kv("curve arms", 11, s), cw))
	}
	out = append(out, m.kv("per hour", 10, m.money(ph, v.HasPerHour, 4)))
	t2 := t2Of(v)
	t2s := t.Lbl.Render("off")
	if t2.Active {
		t2s = t.Money(t2.Net, true, false).Render(core.SolS(t2.Net))
	}
	split := t.Lbl.Render("T2 ") + t2s
	if v.RA.On {
		split += t.Lbl.Render("  RA ") + t.Money(v.RA.Net, true, false).Render(core.SolS(v.RA.Net))
	}
	other := v.PS.Net - t2.Net
	if v.RA.On {
		other -= v.RA.Net
	}
	if other != 0 { // the other live arms' part of the pre-send (MH1 / WF1 / BT / PF1 / GD live)
		split += t.Lbl.Render("  "+x.otherName()+" ") + t.Money(other, true, false).Render(core.SolS(other))
	}
	out = append(out, cut(m.kv("split", 10, split), cw))
	if v.RA.On {
		ra := v.RA
		line := m.kv("re-arm", 10, t.Val.Render(fmt.Sprintf("%d fills", ra.Fills))+t.Lbl.Render(fmt.Sprintf(" %d W", ra.Wins))+
			t.Lbl.Render("  T2 ")+t.Val.Render(fmt.Sprintf("%d fills", t2.Fills))+t.Lbl.Render(fmt.Sprintf(" %d W", t2.Wins)))
		out = append(out, cut(line, cw))
	}
	return out
}

// otherName: the split's third part: "BOTH" / "SELLER" when it is the only live arm next to T2 and RA, else "other".
func (x *V2) otherName() string {
	name, n := "other", 0
	for _, a := range x.b.Arms {
		if a.Key == "t2" || a.Key == "rearm" || a.Key == "mk2p" || !a.HasLive || a.Live == 0 {
			continue
		}
		n++
		if a.Key == "both" || a.Key == "sl1" || a.Key == "sl2" || a.Key == "sl3" || a.Key == "sw1" || a.Key == "mk2" {
			name = a.Name
		}
	}
	if n != 1 {
		return "other"
	}
	return name
}

// runPanelLines: v1's RUN lines and the WALLET (v1's when the log has the start balance, else the run's limits).
func (x *V2) runPanelLines(cw int) []string {
	m := x.m
	t := m.th
	v := m.view
	b := x.b
	out := m.runLines(cw)
	out = append(out, m.subRule("WALLET", cw))
	if v.HasEstNow {
		return append(out, m.walletLines(cw)...)
	}
	out = append(out, t.Lbl.Render("START BALANCE not in the log yet"))
	if b.HasKill {
		ks := t.Val
		if b.KillDist < int64(0.15*core.LAM) {
			ks = t.Bad
		}
		note := " away (start " + m.g("−", "-") + " limit)"
		if b.HasPools {
			note = " away (with pools)"
		}
		out = append(out, m.kv("kill sw.", 10, ks.Render(core.F(float64(b.KillDist)/core.LAM, 3))+t.Lbl.Render(note)))
	}
	if b.HasLock {
		if b.LockFire {
			out = append(out, m.kv("lock", 10, t.Bad.Render("stopped by profit lock")))
		} else {
			out = append(out, m.kv("lock", 10, t.Val.Render(core.F(float64(b.LockDist)/core.LAM, 3))+t.Lbl.Render(" away · peak ")+
				t.Money(b.Peak, true, false).Render(core.Sol(b.Peak, true, 3, true))))
		}
	}
	if v.HasBudget {
		out = append(out, m.kv("budget", 10, t.Val.Render(core.F(float64(v.BudgetLeft)/core.LAM, 3))+t.Lbl.Render(" left of "+core.F(float64(v.BudgetMax)/core.LAM, 2))))
	}
	return out
}

// t2Of: T2's own pre-send figures: with the re-arm on, v1's split (all - re-arm - every tagged kind); without it, the pre-send
// minus every tagged kind (SCH, MH1, PF1, ...: v1's P&L BY ARM KIND row "t2"), so another kind's fills never count as T2's.
func t2Of(v *core.View) core.AggPS {
	if v.RA.On || len(v.Kinds) == 0 {
		if v.RA.On {
			return v.T2
		}
		return v.PS
	}
	t2 := v.PS
	if kr, _ := v.KindRows(); len(kr) > 0 && kr[0].Kind == "t2" {
		k := kr[0]
		t2.FeesCnt -= t2.Fees - k.Fees
		t2.Fills, t2.Wins, t2.NReal, t2.Real, t2.Rent, t2.Fees, t2.FeeN, t2.Net, t2.Sent = k.Fills, k.Wins, k.NReal, k.Real, k.Rent, k.Fees, k.FeeN, k.Net, k.Sent
	}
	return t2
}

// t2Lines: v1's LIVE lines of T2 (fills, W, avg), its windows and the re-arm (the first cells of the ARMS strip).
func (x *V2) t2Lines(cw int) []string {
	m := x.m
	t := m.th
	v := m.view
	ps := v.PS
	sep := t.Dim.Render(" " + m.g("·", "|") + " ")
	if !ps.Active {
		return []string{m.kv("T2", 10, t.Lbl.Render("off"))}
	}
	ps = t2Of(v)
	sent := ps.Sent
	l := t.Val.Render(fmt.Sprintf("%d fills", ps.Fills)) + sep + t.Val.Render(fmt.Sprintf("%d W", ps.Wins))
	if ps.NReal > 0 {
		l += t.Lbl.Render(fmt.Sprintf(" %.0f%%", float64(ps.Wins)/float64(ps.NReal)*100))
	}
	if ps.Fills > 0 {
		avg := int64(float64(ps.Real) / float64(ps.Fills))
		l += sep + t.Lbl.Render("avg ") + t.Money(avg, true, false).Render(core.SolS(avg))
	}
	out := []string{m.kv("T2", 10, l)}
	frames := []string{"⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"}
	arm := t.Val.Render(fmt.Sprint(v.PSOpenNow))
	if v.PSOpenNow > 0 && v.Running {
		sp := frames[m.armFrame%len(frames)]
		if m.ascii {
			sp = []string{"|", "/", "-", "\\"}[m.armFrame%4]
		}
		arm = t.Acc.Render(sp) + " " + t.B.Render(fmt.Sprint(v.PSOpenNow))
	}
	out = append(out, m.kv("windows", 10, arm+t.Lbl.Render(" now")+sep+t.Lbl.Render(core.IC(ps.Armed)+" armed")+sep+t.Lbl.Render(core.IC(sent)+" tries")))
	if v.RA.On {
		out = append(out, m.raLive(cw, sep, frames))
	}
	return out
}

// armCells: every arm other than T2 / RA, one cell each: mode icon, name, the count (fills / would), live or paper SOL.
func (x *V2) armCells() []string {
	m := x.m
	t := m.th
	var out []string
	for _, a := range x.b.Arms {
		if a.Key == "t2" || a.Key == "rearm" {
			continue
		}
		icon := t.Dim.Render(m.g("○", "."))
		switch a.Mode {
		case "LIVE":
			icon = t.Good.Render(m.g("●", "*"))
		case "PROBE":
			icon = t.Warn.Render(m.g("●", "*"))
		case "LOG":
			icon = lipgloss.NewStyle().Foreground(t.Violet).Render(m.g("◐", "o"))
		}
		cnt := ""
		switch {
		case a.Mode == "LIVE" || a.Mode == "PROBE":
			cnt = fmt.Sprintf("%df %dW", a.Fills, a.Wins)
		case a.HasWould:
			cnt = fmt.Sprintf("%dw", a.Would)
		}
		if (a.Key == "mk2p" || a.Key == "sl3") && a.Fills > 0 { // (back in log too: the money shown is its real fills')
			cnt = fmt.Sprintf("%df %dW", a.Fills, a.Wins)
		}
		if len(cnt) >= 6 && len(a.Name) > 5 {
			cnt = " " + cnt
		}
		val := t.Dim.Render(m.g("—", "-"))
		switch {
		case a.HasLive && (a.Mode == "LIVE" || a.Mode == "PROBE" || a.Fills > 0):
			val = t.Money(a.Live, true, false).Render(core.Sol(a.Live, true, 3, true))
		case a.HasPaper:
			val = t.Money(int64(a.Paper*core.LAM), true, false).Render(core.FS(a.Paper, 3)) + t.Dim.Render("p")
		}
		c := icon + " " + t.Val.Render(padRight(a.Name, 5)) + t.Lbl.Render(padLeft(cnt, 6)) + " " + val
		if strings.HasPrefix(a.Status, "stopped") || strings.HasPrefix(a.Status, "back to") || strings.HasPrefix(a.Status, "HELD") {
			c += t.Warn.Render(" " + m.g("▲", "!"))
		}
		out = append(out, c)
	}
	if len(x.b.ArmsOff) > 0 {
		out = append(out, t.Dim.Render(m.g("○", ".")+" off: "+strings.Join(x.b.ArmsOff, ", ")))
	}
	return out
}

// armsStripLines: the full-width ARMS strip: T2 / windows / re-arm as the first column (3 lines), the arm cells in a
// grid beside it (the fewest rows that fit, at least 3); when even one column does not fit beside, the grid goes under.
func (x *V2) armsStripLines(w int) []string {
	m := x.m
	t := m.th
	t2 := x.t2Lines(w)
	cells := x.armCells()
	sep := t.Dim.Render(" " + m.g("│", "|") + " ")
	t2w := 0
	for _, l := range t2 {
		t2w = max(t2w, ansi.StringWidth(l))
	}
	if len(cells) == 0 {
		return t2
	}
	side := w - t2w - ansi.StringWidth(sep)
	flow := x.flowCells(cells, w)
	for rows := max(len(t2), 1); rows <= len(cells) && side > 0; rows++ {
		if rows > len(t2)+len(flow) { // under T2 is shorter
			break
		}
		if gridWidth(cells, rows, sep) <= side {
			g := gridLines(cells, side, rows, sep)
			out := make([]string, max(rows, len(t2)))
			for i := range out {
				l := ""
				if i < len(t2) {
					l = t2[i]
				}
				gl := ""
				if i < len(g) {
					gl = g[i]
				}
				out[i] = fitLine(l, t2w) + sep + gl
			}
			return out
		}
	}
	return append(t2, flow...)
}

// flowCells: the arm cells wrapped into lines of w cells (the medium / phone layouts).
func (x *V2) flowCells(cells []string, w int) []string {
	m := x.m
	sep := m.th.Dim.Render(m.g("  ·  ", "  |  "))
	var out []string
	cur := ""
	for _, c := range cells {
		if cur != "" && ansi.StringWidth(cur)+ansi.StringWidth(sep)+ansi.StringWidth(c) > w {
			out = append(out, cur)
			cur = ""
		}
		if cur != "" {
			cur += sep
		}
		cur += c
	}
	if cur != "" {
		out = append(out, cut(cur, w))
	}
	return out
}

// armsPanelLines: the ARMS panel of the 4-column layout (T2 / windows / re-arm, a rule, the arm cells in columns).
func (x *V2) armsPanelLines(cw int) []string {
	m := x.m
	t := m.th
	out := x.t2Lines(cw)
	cells := x.armCells()
	if len(cells) == 0 {
		return out
	}
	out = append(out, m.subRule("OTHER ARMS", cw))
	sep := t.Dim.Render("  ")
	for rows := 1; rows <= len(cells); rows++ {
		if gridWidth(cells, rows, sep) <= cw {
			return append(out, gridLines(cells, cw, rows, sep)...)
		}
	}
	return append(out, cells...)
}

// needsLines: NEEDS YOU (the alerts, worst first) or "▲ none".
func (x *V2) needsLines(cw, max0 int) []string {
	m := x.m
	t := m.th
	if len(x.b.Needs) == 0 {
		return []string{t.Good.Render(m.g("▲", "!") + " none")}
	}
	var out []string
	for i, n := range x.b.Needs {
		if i == max0-1 && len(x.b.Needs) > max0 {
			out = append(out, t.Lbl.Render(fmt.Sprintf("+%d more", len(x.b.Needs)-i)))
			break
		}
		st := t.Warn
		if n.Sev == "bad" {
			st = t.Bad
		}
		out = append(out, cut(st.Render(m.g("▲", "!")+" "+n.Text), cw))
	}
	return out
}

// lanesLines: per send path: tries / landed / tx behind / fills / SOL.
func (x *V2) lanesLines(cw int) []string {
	m := x.m
	t := m.th
	if len(x.b.Lanes) == 0 {
		return []string{t.Lbl.Render("no tries yet")}
	}
	nw := max(9, min(12, cw-37))
	out := []string{t.Lbl.Render(padRight("path", nw) + padLeft("tries", 7) + padLeft("land", 7) + padLeft("tx", 5) + padLeft("fill", 5) + padLeft("SOL", 8))}
	if !m.ascii {
		out[0] = t.Lbl.Render(padRight("path", nw) + padLeft("tries", 7) + padLeft("land", 7) + padLeft("tx", 5) + padLeft("fill", 5) + padLeft("◎", 8))
	}
	for _, l := range x.b.Lanes {
		name := strings.TrimSuffix(l.Lane, "-ps")
		if name == "speedlanding" {
			name = "speedland"
		}
		landed, lst := m.g("—", "-"), t.Val
		if l.Landed >= 0 {
			landed = fmt.Sprintf("%.1f%%", l.Landed*100)
			if l.Landed >= 0.9995 {
				landed = "100%"
			}
			if l.Landed < 0.9 {
				lst = t.Warn
			}
		}
		tx := m.g("—", "-")
		if l.HasTx {
			tx = core.G0(l.TxBehind)
		}
		pn := t.Dim.Render(padLeft(m.g("—", "-"), 8))
		if l.Fills > 0 {
			pn = t.Money(l.Pnl, true, false).Render(padLeft(core.Sol(l.Pnl, true, 3, true), 8))
		}
		ns := t.Val
		if l.Alert {
			ns = t.Bad
		}
		out = append(out, cut(ns.Render(padRight(cut(name, nw-1), nw))+t.Val.Render(padLeft(core.IC(l.Tries), 7))+lst.Render(padLeft(landed, 7))+
			t.Val.Render(padLeft(tx, 5))+t.Val.Render(padLeft(fmt.Sprint(l.Fills), 5))+pn, cw))
	}
	return out
}

// lockReading: the engine's own peak, floor and run P&L as its log last said them (the wallet's: pools in it, open positions at cost),
// in a run with pools; without its log line, the monitor's peak and floor.
func (x *V2) lockReading() []string {
	b, t := x.b, x.m.th
	if !b.HasPools {
		return nil
	}
	s := func(v int64) string { return core.Sol(v, true, 3, true) }
	if b.EngLock {
		return []string{x.m.kv("engine", 10, t.Money(b.EngPnL, true, false).Render(s(b.EngPnL))+t.Lbl.Render(" run · floor "+s(b.Floor))),
			x.m.kv("", 10, t.Lbl.Render("peak "+s(b.EngPeak)+" · pools in it"))}
	}
	return []string{x.m.kv("wallet", 10, t.Money(b.WithPools, true, false).Render(s(b.WithPools))+t.Lbl.Render(" run · floor "+s(b.Floor))),
		x.m.kv("", 10, t.Lbl.Render("peak "+s(b.Peak)+" · pools in it"))}
}

// safetyLines: the kill switch, the profit lock, the fees against the budget, FLEETSHIELD.
func (x *V2) safetyLines(cw int) []string {
	m := x.m
	t := m.th
	v := m.view
	b := x.b
	var out []string
	if b.HasKill {
		ks := t.Val
		if b.KillDist < int64(0.15*core.LAM) {
			ks = t.Bad
		}
		out = append(out, m.kv("kill sw.", 10, ks.Render(core.F(float64(b.KillDist)/core.LAM, 3))+t.Lbl.Render(" SOL away")))
	} else {
		out = append(out, m.kv("kill sw.", 10, t.Lbl.Render("not known yet")))
	}
	switch {
	case b.LockFire:
		out = append(out, m.kv("lock", 10, t.Bad.Render("FIRED: no new buys")))
	case b.HasLock:
		ls := t.Val
		if b.LockDist < int64(0.05*core.LAM) {
			ls = t.Bad
		}
		out = append(out, m.kv("lock", 10, ls.Render(core.F(float64(b.LockDist)/core.LAM, 3))+t.Lbl.Render(" SOL away")))
		out = append(out, x.lockReading()...)
	default:
		out = append(out, m.kv("lock", 10, t.Lbl.Render("off")))
	}
	if d := v.D24; d != nil && d.Bud24 > 0 {
		st := t.Val
		if d.FeePaused {
			st = t.Bad
		}
		out = append(out, m.kv("fees 24 h", 10, st.Render(core.F(float64(d.Fee24)/core.LAM, 3))+t.Lbl.Render(" / "+core.F(float64(d.Bud24)/core.LAM, 2)+" SOL")))
	} else {
		fb := ""
		if fv, ok := v.PSCfg["fee_budget"].(core.Num); ok && fv.Truthy() {
			fb = " / " + core.F(fv.Float()/core.LAM, 2)
		}
		out = append(out, m.kv("fees", 10, t.Val.Render(core.F(float64(v.PS.Fees)/core.LAM, 3))+t.Lbl.Render(fb+" SOL")))
	}
	fs := ""
	for _, r := range append(append([]mon2.FiltRow(nil), b.Filters.Live...), b.Filters.Log...) {
		if r.Key == "fleetra" {
			fs = "log"
			if r.Live {
				fs = "LIVE"
			}
		}
	}
	for _, q := range b.Filters.Quiet {
		if q == "FLEETSHIELD" && fs == "" {
			fs = "on, nothing blocked"
		}
	}
	if fs != "" {
		dot := t.StateDot("on", m.ascii)
		if fs == "log" {
			dot = t.StateDot("part", m.ascii)
		}
		out = append(out, m.kv("fleetshld", 10, dot+" "+t.Val.Render(fs)))
	}
	return out
}

// presendLines: v1's PRE-SEND block (size, tries a slot, the exit) and the re-arm's size.
func (x *V2) presendLines(cw int) []string {
	m := x.m
	t := m.th
	v := m.view
	var out []string
	B := m.cfgBlocks()
	if len(B) > 0 {
		for _, l := range B[0].lines {
			s := l.long
			if ansi.StringWidth(s) > cw {
				s = l.short
			}
			out = append(out, cut(s, cw))
		}
	}
	if ra := v.RA; ra.On && ra.Cfg.Spend > 0 {
		out = append(out, cut(t.Lbl.Render("re-arm ")+t.Val.Render(core.F(float64(ra.Cfg.Spend)/core.LAM, 2)+" SOL")+
			t.Lbl.Render(fmt.Sprintf(" · gap %d", ra.Cfg.Gap)), cw))
	}
	return out
}

// panelsRow: NEEDS YOU, LANES, SAFETY (and PRE-SEND when there is room) side by side, in v1's panels.
func (x *V2) panelsRow(w, maxH int) (string, int) {
	m := x.m
	type pc struct {
		title string
		lines []string
		nat   int
	}
	gap := 1
	lanes := x.lanesLines(60)
	safety := x.safetyLines(40)
	pre := x.presendLines(44)
	nat := func(ls []string) int {
		n := 0
		for _, l := range ls {
			n = max(n, ansi.StringWidth(l))
		}
		return n + 4
	}
	ps := []pc{{"LANES", lanes, nat(lanes)}, {"SAFETY", safety, nat(safety)}}
	if w >= 150 && len(pre) > 0 {
		ps = append(ps, pc{"PRE-SEND", pre, nat(pre)})
	}
	used := 0
	for _, p := range ps {
		used += p.nat + gap
	}
	nw := w - used
	if nw < 40 && len(ps) > 2 { // too narrow: drop PRE-SEND
		ps = ps[:2]
		used = 0
		for _, p := range ps {
			used += p.nat + gap
		}
		nw = w - used
	}
	nw = max(30, nw)
	h := 0
	for _, p := range ps {
		h = max(h, len(p.lines))
	}
	needs := x.needsLines(nw-4, max(2, min(maxH-2, 6)))
	h = max(h, min(len(needs), 4))
	h = min(h, max(1, maxH-2))
	out := []string{m.panel("NEEDS YOU", "", strings.Join(needs, "\n"), nw, h+2)}
	for i, p := range ps {
		pw := p.nat
		if i == len(ps)-1 {
			pw = w - nw - gap - (used - p.nat - gap)
		}
		out = append(out, m.panel(p.title, "", strings.Join(p.lines, "\n"), pw, h+2))
	}
	return hcat(gap, out...), h + 2
}

func (x *V2) nowWide(w, bh int) string {
	m := x.m
	ncols := 4
	if w < 180 {
		ncols = 3
	}
	gap := 1
	cw := (w - gap*(ncols-1)) / ncols
	lastW := w - (cw+gap)*(ncols-1)
	inner := cw - 4
	big := 3
	hero := m.heroLines(inner, big, false)
	run := x.runPanelLines(inner)
	extra := x.heroExtra(inner)
	var arms []string
	if ncols == 4 {
		arms = x.armsPanelLines(lastW - 4)
	}
	base := max(len(run), len(hero)+len(extra))
	if ncols == 4 {
		base = max(base, len(arms))
	}
	if bh >= 40 {
		base = max(base, 9)
	}
	card := m.cardLines(inner, false, base)
	topH := max(base, len(card))
	for len(hero)+len(extra) < topH {
		hero = append(hero, "")
	}
	hero = append(hero, extra...)
	ph := topH + 2
	ct, _ := m.cardTitle() // (v1's right part is its "s: today" key: not in v2)
	heroRight := ""
	if x.b.HasPools {
		heroRight = "whole wallet"
	}
	panels := []string{m.panel("RUN P&L", heroRight, strings.Join(hero, "\n"), cw, ph), m.panel(ct, "", strings.Join(card, "\n"), cw, ph)}
	if ncols == 4 {
		panels = append(panels, m.panel("RUN", "", strings.Join(run, "\n"), cw, ph), m.panel("ARMS", "", strings.Join(arms, "\n"), lastW, ph))
	} else {
		panels = append(panels, m.panel("RUN", "", strings.Join(run, "\n"), lastW, ph))
	}
	out := []string{hcat(gap, panels...)}
	used := ph
	if ncols == 3 {
		strip := x.armsStripLines(w - 4)
		out = append(out, m.panel("ARMS", "", strings.Join(strip, "\n"), w, len(strip)+2))
		used += len(strip) + 2
	}
	row, rh := x.panelsRow(w, 8)
	out = append(out, row)
	used += rh
	rest := bh - used
	chartH := max(7, min(14, rest*40/100))
	if rest-chartH < 6 {
		chartH = max(5, rest-6)
	}
	if rest >= 11 { // the chart only with room for the last trades under it
		out = append(out, m.chartPanel(w, min(chartH, rest)))
		used += min(chartH, rest)
	}
	if bh-used >= 3 {
		out = append(out, x.tradesPanel(w, bh-used))
	}
	return strings.Join(out, "\n")
}

func (x *V2) nowMedium(w, bh int) string {
	m := x.m
	t := m.th
	v := m.view
	var out []string
	hero := m.heroLines(40, 3, false)
	hw := 0
	for _, l := range hero {
		hw = max(hw, ansi.StringWidth(l))
	}
	hw += 3
	side := []string{t.PanelTitle.Render("RUN P&L")}
	if x.b.HasPools {
		side[0] += t.Lbl.Render("  whole wallet")
	}
	side = append(side, x.heroExtra(w-hw)...)
	if ath, low, _, fromShort, ok := m.athLines(10, "", w-hw); ok {
		if s := ath + "  " + fromShort; ansi.StringWidth(s) <= w-hw {
			ath = s
		}
		side = append(side, ath, low)
	}
	hh := max(len(hero), len(side))
	out = append(out, hcat(0, block(strings.Join(hero, "\n"), hw, hh), block(strings.Join(side, "\n"), w-hw, hh)))
	rl := m.runLines(w)
	out = append(out, cut(rl[0]+"   "+rl[1], w))
	b := x.b
	var lim []string
	if b.HasKill {
		lim = append(lim, t.Lbl.Render("kill sw. ")+t.Val.Render(core.F(float64(b.KillDist)/core.LAM, 3))+t.Lbl.Render(" away"))
	}
	if b.HasLock {
		lim = append(lim, t.Lbl.Render("lock ")+t.Val.Render(core.F(float64(b.LockDist)/core.LAM, 3))+t.Lbl.Render(" away"))
	}
	if v.HasBudget {
		lim = append(lim, t.Lbl.Render("budget ")+t.Val.Render(core.F(float64(v.BudgetLeft)/core.LAM, 3)))
	}
	if len(lim) > 0 {
		out = append(out, cut(strings.Join(lim, "   "), w))
	}
	ct, _ := m.cardTitle()
	cl := m.cardLines(w, true, 0)
	c := m.card()
	out = append(out, cut(t.AccB.Render(ct)+"  "+cl[0], w))
	out = append(out, cut(t.Lbl.Render("buy ")+t.Pos.Render(fmt.Sprint(c.Buys))+t.Lbl.Render(" / sell ")+t.Neg.Render(fmt.Sprint(c.Sells))+t.Dim.Render("   ")+cl[len(cl)-1], w))
	out = append(out, m.liveCompact(w))
	out = append(out, x.flowCells(x.armCells(), w)...)
	if len(x.b.Needs) > 0 {
		out = append(out, x.needsLines(w, 2)...)
	} else {
		out = append(out, t.Lbl.Render("NEEDS YOU ")+t.Good.Render(m.g("▲", "!")+" none"))
	}
	used := 0
	for _, s := range out {
		used += lines(s)
	}
	rest := bh - used
	chartH := 4
	switch {
	case rest >= 20:
		chartH = 8
	case rest >= 14:
		chartH = 6
	case rest >= 10:
		chartH = 5
	}
	if rest-chartH >= 4 {
		out = append(out, m.chartBlock(w, chartH, true))
		used += chartH
	}
	if bh-used > 1 {
		out = append(out, x.tradesBlock(w, bh-used))
	}
	return strings.Join(out, "\n")
}

func (x *V2) nowNarrow(w, bh int) string {
	m := x.m
	t := m.th
	v := m.view
	b := x.b
	var out []string
	sd, stt := m.statusDot()
	out = append(out, cut(sd+" "+stt+"  "+t.Lbl.Render(m.runLines(w)[1]), w))
	hero := m.heroLines(w, 2, false)
	out = append(out, hero...)
	out = append(out, x.heroExtra(w)...)
	var lim []string
	if b.HasKill {
		lim = append(lim, t.Lbl.Render("kill ")+t.Val.Render(core.F(float64(b.KillDist)/core.LAM, 2)))
	}
	if b.HasLock {
		lim = append(lim, t.Lbl.Render("lock ")+t.Val.Render(core.F(float64(b.LockDist)/core.LAM, 2)))
	}
	if b.HasPeak {
		lim = append(lim, t.Lbl.Render("peak ")+t.Money(b.Peak, true, false).Render(core.Sol(b.Peak, true, 3, true)))
	}
	if len(lim) > 0 {
		out = append(out, cut(strings.Join(lim, t.Dim.Render(" · ")), w))
	}
	if b.Closed > 0 {
		out = append(out, cut(t.Lbl.Render("win ")+t.Val.Render(fmt.Sprintf("%.0f%%", float64(b.Wins)/float64(b.Closed)*100))+t.Lbl.Render(fmt.Sprintf(" of %d", b.Closed)), w))
	}
	out = append(out, m.rule("NEEDS YOU", "", w))
	out = append(out, x.needsLines(w, 3)...)
	out = append(out, m.rule("ARMS", "", w))
	out = append(out, m.liveCompact(w))
	out = append(out, x.flowCells(x.armCells(), w)...)
	_ = v
	out = append(out, x.tradesBlock(w, min(14, max(4, bh/2))))
	return strings.Join(out, "\n")
}

// whyOf: a trade's "why" from the board (the alert mark first).
func (x *V2) whyOf(tr *core.Trade) (string, bool) {
	r := x.rows[tr.ID]
	if r == nil {
		return "", false
	}
	if r.Alert {
		return x.m.g("▲ ", "! ") + r.Why, true
	}
	return r.Why, false
}

// tradesPanel: v1's LAST TRADES panel with the "why" column when it fits, else the newest trade's why in its title.
func (x *V2) tradesPanel(w, h int) string {
	m := x.m
	t := m.th
	v := m.view
	tl := core.SortedTrades(v.Trades, "all")
	n := max(0, h-3)
	rows := tl[:min(len(tl), n)]
	var nps int
	for _, tr := range v.Trades {
		if tr.Kind == "PS" {
			nps++
		}
	}
	right := t.Lbl.Render(fmt.Sprintf("%d positions", nps))
	if len(rows) == 0 {
		return m.panel("LAST TRADES", right, t.Lbl.Render("no trades yet"), w, h)
	}
	table, hasWhy := x.tradeTable(w-4, rows, -1)
	if !hasWhy {
		if why, alert := x.whyOf(rows[0]); why != "" {
			st := t.Lbl
			if alert {
				st = t.Warn
			}
			right = t.Lbl.Render(core.Short(rows[0].Mint, 8)+": ") + st.Render(why) + t.Dim.Render("  "+m.g("·", "|")+"  ") + right
			if ansi.StringWidth(right) > w-20 {
				right = cut(right, w-20)
			}
		}
	}
	return m.panel("LAST TRADES", right, table, w, h)
}

// tradesBlock: the medium / narrow layouts' last trades under a rule.
func (x *V2) tradesBlock(w, h int) string {
	m := x.m
	v := m.view
	tl := core.SortedTrades(v.Trades, "all")
	n := max(0, h-2)
	rows := tl[:min(len(tl), n)]
	head := m.rule("LAST TRADES", "", w)
	if len(rows) == 0 {
		return head + "\n" + m.th.Lbl.Render("no trades yet")
	}
	tb, _ := x.tradeTable(w, rows, -1)
	return head + "\n" + tb
}

// wideType: a wider type column when a row's arm has a long name (SELLER 3, MARKHOR POOLS): the whole name, else "MK POOLS",
// for which the fv, riv and via columns give way in turn, else as it is (the short name). The last column keeps 4 cells or more.
func (m *Model) wideType(cols []tcol, fixed, w int, rows []*core.Trade) ([]tcol, int) {
	long := 0
	for _, tr := range rows {
		if tr.Skip == nil {
			long = max(long, len(m.kindTag(tr)))
		}
	}
	at := -1
	for i, c := range cols {
		if c.title == "type" || c.title == "typ" {
			at = i
		}
	}
	if long <= 6 || at < 0 || cols[len(cols)-1].w != 0 {
		return cols, fixed
	}
	was := cols[at].w
	set := func(want int) ([]tcol, int) {
		cols[at].w = max(was, want)
		return cols, fixed + cols[at].w - was
	}
	const why = 16 + 1 + 22 // (what the "why" column needs: tradeTable)
	for _, need := range []int{why, 6} {
		for _, want := range []int{long, 8} {
			if w-fixed-(want-was) >= need {
				return set(want)
			}
		}
	}
	try, tf := append([]tcol(nil), cols...), fixed
	for _, give := range []string{"fv", "riv", "via"} {
		for i := range try {
			if try[i].title == give {
				tf -= try[i].w + 1
				try = append(try[:i:i], try[i+1:]...)
				break
			}
		}
		if w-tf-(8-was) >= 4 {
			cols, fixed = try, tf
			return set(8)
		}
	}
	return cols, fixed
}

// tradeTable: v1's trades table (the same columns, styles, zebra, flag dots, links) plus a "why" column when it fits;
// true = the column is in.
func (x *V2) tradeTable(w int, rows []*core.Trade, sel int) (string, bool) {
	m := x.m
	t := m.th
	cols := tradeCols(w, m.usdFirst && m.view.Price != 0, m.viaOn(), m.armOn())
	var add5 []tcol
	if m.fvOn() && w >= 110 {
		add5 = append(add5, tcol{"fv", 4, true})
	}
	if R := m.view.V5; R != nil && w >= 110 {
		if R.FlowOn {
			add5 = append(add5, tcol{"b+1", 5, true})
		}
		if R.RivalOn {
			add5 = append(add5, tcol{"riv", 7, true})
		}
	}
	if len(add5) > 0 {
		for i, c := range cols {
			if c.title == "client" {
				cols = append(cols[:i:i], append(add5, cols[i:]...)...)
				break
			}
		}
	}
	if sel >= 0 {
		cols = append([]tcol{{"", 1, false}}, cols...)
	}
	fixed := 0
	for _, c := range cols {
		fixed += c.w + 1
	}
	dotInType := false
	if m.view.Filt.NFlagged() > 0 {
		at := 0
		if sel >= 0 {
			at = 1
		}
		if fixed+2 <= w-4 {
			cols = append(cols[:at:at], append([]tcol{{"flag", 1, false}}, cols[at:]...)...)
			fixed += 2
		} else {
			dotInType = true
		}
	}
	cols, fixed = m.wideType(cols, fixed, w, rows)
	// the why column: the last (flexible) column keeps up to 16 cells, why takes the rest (>= 22)
	hasWhy := false
	if last := &cols[len(cols)-1]; last.w == 0 {
		room := w - fixed
		if room >= 16+1+22 {
			last.w = 16
			fixed += 17
			cols = append(cols, tcol{"why", 0, false})
			hasWhy = true
		}
	}
	if last := &cols[len(cols)-1]; last.w == 0 {
		last.w = max(4, w-fixed)
	}
	data := make([][]string, len(rows))
	styles := make([][]lipgloss.Style, len(rows))
	for i, tr := range rows {
		cells, sts := m.tradeCells(tr, cols)
		if dotInType && m.flagged(tr) {
			for j, c := range cols {
				if (c.title == "type" || c.title == "typ" || c.title == "ty") && c.w > 0 {
					r := []rune(typeShort(m.kindTag(tr), c.w-1, cells[j]))
					if len(r) >= c.w {
						r = r[:c.w-1]
					}
					cells[j] = string(r) + m.dot()
					sts[j] = m.th.Warn
				}
			}
		}
		if hasWhy {
			j := len(cols) - 1
			why, alert := x.whyOf(tr)
			cells[j], sts[j] = why, t.Lbl
			if alert {
				sts[j] = t.Warn
			}
		}
		if sel >= 0 && i == sel {
			cells[0] = m.g("▸", ">")
		}
		for j := range cells {
			cells[j] = ansi.Truncate(cells[j], cols[j].w, "…")
		}
		data[i], styles[i] = cells, sts
	}
	headers := make([]string, len(cols))
	sortCol := -1
	for j, c := range cols {
		headers[j] = m.headerText(c, sel >= 0)
		if c.title == "why" {
			headers[j] = "why"
		}
		if sel >= 0 && sortKeyOf(c.title) == sortKeys[m.sortCol] && c.title != "" {
			sortCol = j
		}
	}
	tb := table.New().
		Border(lipgloss.NormalBorder()).
		BorderTop(false).BorderBottom(false).BorderLeft(false).BorderRight(false).BorderColumn(false).
		BorderHeader(false).
		BorderStyle(t.Rule).
		Headers(headers...).
		Rows(data...).
		StyleFunc(func(row, col int) lipgloss.Style {
			c := cols[col]
			base := lipgloss.NewStyle().Width(c.w + 1).PaddingRight(1)
			if c.title == "" {
				base = lipgloss.NewStyle().Width(1)
			}
			if c.right {
				base = base.Align(lipgloss.Right)
			}
			if row == table.HeaderRow {
				if col == sortCol {
					return base.Inherit(t.Acc).Bold(true)
				}
				return base.Inherit(t.Lbl).Bold(false)
			}
			s := base.Inherit(styles[row][col])
			if c.title == "mint" && m.linksOn() {
				s = s.Hyperlink(gmgnURL(rows[row].Mint))
			}
			if !t.Mono && row%2 == 1 {
				s = s.Background(t.Zebra)
			}
			if row == sel {
				s = s.Background(t.SelBg).Bold(true)
				if t.Mono {
					s = s.Reverse(true)
				}
			}
			return s
		})
	return tb.Render(), hasWhy
}

// ------------------------------------------------------------------------------------------------- TRADES

// TradesKey: v1's Trades keys (select, sort, filter, find, skips, flagged-by, copy); enter / esc / tabs / q are the
// caller's. The v1 model's selection is the source of the DETAIL pane.
func (x *V2) TradesKey(msg tea.KeyPressMsg) tea.Cmd {
	m := x.m
	m.tab = 3
	m.detail = nil
	return m.onKey(msg)
}

// TradesWheel scrolls the selection.
func (x *V2) TradesWheel(d int) { x.m.tab = 3; x.m.scrollBy(d) }

// SelectNewest: the Trades selection on the first row of the current order (NOW's enter); false = no trade.
func (x *V2) SelectNewest() bool {
	m := x.m
	x.armKey, x.armName = "", ""
	m.tradeRows = m.filteredTrades()
	m.tradeSel, m.tradeTop = 0, 0
	return len(m.tradeRows) > 0 && x.Selected() != nil
}

// Searching: v1's mint search is open (every key goes to it).
func (x *V2) Searching() bool { return x.m.searching }

// Selected: the selected trade's board row (nil = none).
func (x *V2) Selected() *mon2.TradeRow {
	m := x.m
	if len(m.tradeRows) == 0 {
		return nil
	}
	tr := m.tradeRows[max(0, min(m.tradeSel, len(m.tradeRows)-1))]
	return x.rows[tr.ID]
}

// SelectedWhy: the selected trade's why (TRADES' status line when the table has no why column); "" = none.
func (x *V2) SelectedWhy() (string, bool) {
	r := x.Selected()
	if r == nil || r.Why == "" {
		return "", false
	}
	s := core.Short(r.Mint, 8) + ": " + r.Why
	if r.Alert {
		s = core.Short(r.Mint, 8) + ": " + x.m.g("▲ ", "! ") + r.Why
	}
	return s, r.Alert
}

// Flash: v1's footer message (copied ..., mouse ...) while it is fresh.
func (x *V2) Flash() string {
	m := x.m
	if m.flash != "" && m.now().Sub(m.flashMsgAt) < 4e9 {
		return m.th.Good.Render(m.flash)
	}
	return ""
}

// Trades: v1's Trades tab (header line, table with the why column, the flagged-by panel) and the DETAIL pane of the
// selected trade under it.
func (x *V2) Trades(w, bh int, detail func(r *mon2.TradeRow, w int) []string) string {
	m := x.m
	m.tab = 3
	t := m.th
	tl := m.filteredTrades()
	if x.armKey != "" { // the ARMS tab's enter: this arm's positions only
		var k []*core.Trade
		for _, tr := range tl {
			if r := x.rows[tr.ID]; r != nil && r.Arm == x.armKey {
				k = append(k, tr)
			}
		}
		tl = k
	}
	m.tradeRows = tl
	n := len(tl)
	if n == 0 {
		m.tradeSel = 0
	} else {
		m.tradeSel = max(0, min(m.tradeSel, n-1))
	}
	var wins int
	var tot int64
	for _, tr := range tl {
		if tr.HasPnl {
			tot += tr.Pnl
			if tr.Pnl > 0 {
				wins++
			}
		}
	}
	nsk := 0
	for _, tr := range tl {
		if tr.Skip != nil {
			nsk++
		}
	}
	left := t.AccB.Render("TRADES ") + t.Acc.Render(filters[m.tfilter]) + t.Lbl.Render(fmt.Sprintf("  (%d)", n-nsk))
	if x.armKey != "" {
		left += t.Lbl.Render("  arm ") + t.Acc.Render(x.armName) + t.Dim.Render("  esc clears")
	}
	if m.skipsMode > 0 {
		left += t.Warn.Render("  + "+map[int]string{1: "filter skips", 2: "all skips"}[m.skipsMode]) + t.Lbl.Render(fmt.Sprintf(" %d", nsk))
	}
	if m.query != "" && !m.searching {
		left += t.Lbl.Render("  mint ") + t.Val.Render(m.query+"…") + t.Dim.Render("  esc clears")
	}
	if !(sortKeys[m.sortCol] == "time" && !m.sortAsc) {
		left += t.Lbl.Render("  sort ") + t.Acc.Render(m.sortLabel())
	}
	right := t.Lbl.Render(fmt.Sprintf("%dW  ", wins)) + t.Money(tot, true, false).Render(core.SolS(tot))
	if w >= 100 {
		right += t.Dim.Render("   o sort  O order  f filter  t skips  / find  c copy  enter details")
	} else if w >= 70 {
		right += t.Dim.Render("   o sort  f filter  / find")
	}
	out := []string{lr(left, right, w)}
	if m.searching {
		m.search.SetWidth(max(10, w-4))
		out = append(out, m.search.View())
	}
	var why []string
	if n > 0 && tl[min(m.tradeSel, n-1)].Skip != nil {
		why = m.skipLines(tl[min(m.tradeSel, n-1)].Skip, w)
	} else if m.tradeInfo && n > 0 {
		why = append([]string{m.rule("BLOCKED BY", "", w)}, m.whyLines(tl[min(m.tradeSel, n-1)], w)...)
	}
	// the DETAIL pane (the selected trade's setup, our buy, what followed, the filters, the whale)
	var pane []string
	if n > 0 && detail != nil && bh >= 20 && len(why) == 0 {
		if r := x.rows[tl[min(m.tradeSel, n-1)].ID]; r != nil {
			dl := detail(r, w-4)
			ph := min(len(dl)+2, max(5, bh/3))
			pane = strings.Split(m.panel("DETAIL", t.Lbl.Render("enter: full details"), strings.Join(dl, "\n"), w, ph), "\n")
		}
	}
	rowsAvail := max(1, bh-len(out)-1-len(why)-len(pane))
	if m.tradeSel < m.tradeTop {
		m.tradeTop = m.tradeSel
	}
	if m.tradeSel >= m.tradeTop+rowsAvail {
		m.tradeTop = m.tradeSel - rowsAvail + 1
	}
	m.tradeTop = max(0, min(m.tradeTop, max(0, n-rowsAvail)))
	if n == 0 {
		msg := "no trades"
		if x.armKey != "" {
			msg = "no live positions of " + x.armName + " (esc: every arm)"
		} else if filters[m.tfilter] != "all" || m.query != "" {
			msg += " for this filter"
		}
		out = append(out, t.Lbl.Render(msg))
		return strings.Join(out, "\n")
	}
	vis := tl[m.tradeTop:min(n, m.tradeTop+rowsAvail)]
	tb, _ := x.tradeTable(w, vis, m.tradeSel-m.tradeTop)
	tbl := strings.Split(tb, "\n")
	out = append(out, tbl...)
	out = append(out, why...)
	if len(pane) > 0 {
		for len(out)+len(pane) < bh {
			out = append(out, "")
		}
		out = append(out, pane...)
	}
	return strings.Join(out, "\n")
}

// ------------------------------------------------------------------------------------------------- FILTERS

// Filters: the FILTERS tab in v1's table look: LIVE (blocking) and LOG (would block) with the v2 names, saved,
// blocked, would win / lose, what; the filters with nothing blocked, the totals, the blocklist.
func (x *V2) Filters(w int) []string {
	m := x.m
	t := m.th
	F := x.b.Filters
	sep := t.Dim.Render(m.g("│", "|"))
	violet := lipgloss.NewStyle().Foreground(t.Violet)
	tagLive, tagLog := t.Good.Render(m.g("●", "*")), violet.Render(m.g("●", "o"))
	verdict := func(v string) string {
		switch v {
		case "earning":
			return t.Good.Render(m.g("✓", "+"))
		case "costing":
			return t.Bad.Render(m.g("✗", "x"))
		case "none":
			return t.Dim.Render(m.g("·", "."))
		}
		return t.Lbl.Render("~")
	}
	wide := w >= 110
	mid := w >= 80
	nameW := 16
	head := padRight("   filter", nameW+4) + padLeft("saved", 8) + " " + padRight("src", 5)
	if mid {
		head += sep + padLeft("blocked", 8) + " " + sep
	}
	if wide {
		head += padLeft("would win", 14) + " " + sep + padLeft("would lose", 14) + "   what"
	}
	out := []string{m.rule("FILTERS", tagLive+t.Lbl.Render(" live: blocks trades  ")+tagLog+t.Lbl.Render(" log only: would-have (real fills)"), w),
		t.Lbl.Render(cut("saved = what its blocks would have lost · cal = expected live value · real = real fills · "+m.g("✓", "+")+" saved  ~ even  "+m.g("✗", "x")+" cost", w)),
		t.Lbl.Render(cut(head, w))}
	row := func(r mon2.FiltRow, tag string) string {
		saved, src := t.Dim.Render(padLeft(m.g("—", "-"), 8)), padRight("", 5)
		if r.HasSave {
			saved = t.Money(int64(r.Saved*core.LAM), true, true).Render(padLeft(core.FS(r.Saved, 3), 8))
			src = t.Lbl.Render(padRight(r.Src, 5))
		}
		l := tag + " " + verdict(r.Verdict) + " " + t.Val.Render(padRight(cut(r.Name, nameW-1), nameW)) + saved + " " + src
		if mid {
			l += sep + t.Val.Render(padLeft(core.IC(int64(r.Blocked)), 8)) + " " + sep
		}
		if wide {
			// a blocked winner cost us (red), a blocked loser saved us (green): v1's colors from the filter's side
			ww := t.Lbl.Render(padLeft(fmt.Sprint(r.WinN), 4)) + t.Money(int64(-r.WinSol*core.LAM), r.WinN > 0, false).Render(padLeft(core.FS(r.WinSol, 3), 10))
			ll := t.Lbl.Render(padLeft(fmt.Sprint(r.LoseN), 4)) + t.Money(int64(-r.LoseSol*core.LAM), r.LoseN > 0, false).Render(padLeft(core.FS(r.LoseSol, 3), 10))
			l += ww + " " + sep + ll + "   " + t.Lbl.Render(r.Note)
		}
		return cut(l, w)
	}
	out = append(out, m.subRule("LIVE · blocking", w))
	if len(F.Live) == 0 {
		out = append(out, t.Lbl.Render("  nothing blocked yet"))
	}
	for _, r := range F.Live {
		out = append(out, row(r, tagLive))
	}
	out = append(out, m.subRule("LOG · would block, scored on real fills", w))
	if len(F.Log) == 0 {
		out = append(out, t.Lbl.Render("  nothing flagged yet"))
	}
	for _, r := range F.Log {
		out = append(out, row(r, tagLog))
	}
	if len(F.Quiet) > 0 {
		out = append(out, wrapLines([]string{t.Lbl.Render(fmt.Sprintf("%d with no blocks yet: ", len(F.Quiet))) + t.Dim.Render(strings.Join(F.Quiet, ", "))}, w, 4)...)
	}
	tot := func(label string, saved float64, src string, blocked, wn int, ws float64, ln int, ls float64, note string) string {
		l := t.B.Render(padRight(label, nameW+4)) + t.Money(int64(saved*core.LAM), true, true).Render(padLeft(core.FS(saved, 3), 8)) + " " + t.Lbl.Render(padRight(src, 5))
		if mid {
			l += sep + t.Val.Render(padLeft(core.IC(int64(blocked)), 8)) + " " + sep
		}
		if wide {
			l += t.Lbl.Render(padLeft(fmt.Sprint(wn), 4)) + t.Money(int64(-ws*core.LAM), wn > 0, false).Render(padLeft(core.FS(ws, 3), 10)) + " " + sep +
				t.Lbl.Render(padLeft(fmt.Sprint(ln), 4)) + t.Money(int64(-ls*core.LAM), ln > 0, false).Render(padLeft(core.FS(ls, 3), 10)) + "   " + t.Lbl.Render(note)
		}
		return cut(l, w)
	}
	out = append(out, m.subRule("TOTALS", w))
	out = append(out, tot("LIVE (unique)", F.LiveTot, F.LiveTotSrc, F.LiveBlocked, F.LiveWinN, F.LiveWinSol, F.LiveLoseN, F.LiveLoseSol, "each blocked trigger once"))
	out = append(out, tot("LOG (unique)", F.LogTot, "real", F.LogBlocked, F.LogWinN, F.LogWinSol, F.LogLoseN, F.LogLoseSol, "each real fill once"))
	if F.Blocklist != "" {
		out = append(out, wrapLines([]string{t.Lbl.Render("blocklist  ") + t.Val.Render(F.Blocklist)}, w, 11)...)
	}
	if F.RearmSkips > 0 {
		out = append(out, t.Dim.Render(fmt.Sprintf("re-arm skips %s have no value (no shadow window)", core.IC(F.RearmSkips))))
	}
	return out
}

// ------------------------------------------------------------------------------------------------- OTHER

// Other: LANES and the side lines (FRA, FLASH, PAYOUT, PRELOADS) in v1's panels.
func (x *V2) Other(w int) []string {
	m := x.m
	t := m.th
	b := x.b
	lanes := x.lanesLines(w - 4)
	lanes = append(lanes, t.Dim.Render(cut("landed = tries seen on chain · tx = median transactions ahead of our fills in their slot", w-4)))
	out := strings.Split(m.panel("LANES", "", strings.Join(lanes, "\n"), w, len(lanes)+2), "\n")
	if len(b.Side) == 0 {
		return append(out, t.Dim.Render(" FRA / FLASH / PAYOUT: pass --fra-file, --flash-file, --payout-log"))
	}
	// one panel each, side by side when they fit, else one under the other
	n := len(b.Side)
	cw := (w - (n - 1)) / n
	if cw < 40 {
		for _, s := range b.Side {
			body := wrapLines(x.sideLines(s), w-4, 2)
			out = append(out, strings.Split(m.panel(s.Name, "", strings.Join(body, "\n"), w, len(body)+2), "\n")...)
		}
		return out
	}
	var ps []string
	h := 0
	bodies := make([][]string, n)
	for i, s := range b.Side {
		bodies[i] = wrapLines(x.sideLines(s), cw-4, 2)
		h = max(h, len(bodies[i]))
	}
	for i, s := range b.Side {
		pw := cw
		if i == n-1 {
			pw = w - (cw+1)*(n-1)
		}
		ps = append(ps, m.panel(s.Name, "", strings.Join(bodies[i], "\n"), pw, h+2))
	}
	return append(out, strings.Split(hcat(1, ps...), "\n")...)
}

// sideLines: an OTHER block's lines (its text, then its more lines; a warning gets the mark).
func (x *V2) sideLines(s mon2.SideLine) []string {
	out := []string{x.sideStyle(s.Sev).Render(s.Text)}
	for _, l := range s.More {
		mark := ""
		if l.Sev != "" {
			mark = x.m.g("▲", "!") + " "
		}
		out = append(out, x.sideStyle(l.Sev).Render(mark+l.Text))
	}
	return out
}

func (x *V2) sideStyle(sev string) lipgloss.Style {
	t := x.m.th
	switch sev {
	case "warn":
		return t.Warn
	case "bad":
		return t.Bad
	}
	return t.Val
}
