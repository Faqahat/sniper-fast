package ui2

import (
	"fmt"
	"strings"

	"charm.land/lipgloss/v2"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
)

// render draws the whole screen at w x h.
func (m *Model) render(w, h int) string {
	t := m.th
	if w < 40 || h < 10 {
		return block(t.Warn.Render("terminal too small")+"\n"+t.Lbl.Render(fmt.Sprintf("need 40x10, have %dx%d", w, h)), w, h)
	}
	if m.loading || m.board == nil {
		return m.loadingScreen(w, h)
	}
	head := m.header(w)
	tabs := m.tabsLine(w)
	foot := m.footer(w)
	bh := h - 3
	var body string
	switch {
	case m.showHelp:
		body = m.help(w, bh)
	case m.tab == 0:
		body = m.scrolled(m.now0(w), bh)
	case m.tab == 1:
		body = m.trades(w, bh)
	case m.tab == 2:
		body = m.scrolled(m.filters(w), bh)
	case m.tab == 3:
		body = m.scrolled(m.other(w), bh)
	default:
		body = m.logv.View(w, bh)
	}
	return head + "\n" + tabs + "\n" + block(body, w, bh) + "\n" + foot
}

// scrolled shows the lines from the tab's scroll offset (the offset is clamped so the last page stays full).
func (m *Model) scrolled(ls []string, bh int) string {
	off := m.scroll[m.tab]
	if mx := max(0, len(ls)-bh); off > mx {
		off = mx
		m.scroll[m.tab] = off
	}
	if off > 0 {
		ls = ls[off:]
	}
	if len(ls) > bh && bh > 1 {
		ls = append(ls[:bh-1:bh-1], m.th.Dim.Render(fmt.Sprintf("  ▼ %d more (↓ / pgdown)", len(ls)-(bh-1))))
	}
	return strings.Join(ls, "\n")
}

func (m *Model) loadingScreen(w, h int) string {
	t := m.th
	done, tot := m.L.Progress()
	frac := float64(done) / float64(max(1, tot))
	src := m.ctx.Src
	name := "run"
	if src.HasRun {
		name = fmt.Sprintf("%s r%d", src.Region, src.Run)
	}
	msg := fmt.Sprintf("loading %s  %.0f%%   %s / %s MB", name, frac*100, core.FC(float64(done)/1e6, 1), core.FC(float64(tot)/1e6, 1))
	if m.L.Resumed {
		msg += fmt.Sprintf("   (from the checkpoint at %s MB)", core.FC(float64(m.L.ResumeAt)/1e6, 0))
	}
	bw := max(10, min(60, w-8))
	n := int(frac * float64(bw))
	bar := t.Acc.Render(strings.Repeat("━", n)) + t.Dim.Render(strings.Repeat("─", bw-n))
	body := "\n\n" + lipgloss.PlaceHorizontal(w, lipgloss.Center, t.AccB.Render("dipmon v2")) + "\n\n" +
		lipgloss.PlaceHorizontal(w, lipgloss.Center, t.Val.Render(msg)) + "\n\n" + lipgloss.PlaceHorizontal(w, lipgloss.Center, bar) + "\n\n" +
		lipgloss.PlaceHorizontal(w, lipgloss.Center, t.Dim.Render("read-only "+m.g.Dot+" q quits"))
	return block(body, w, h)
}

// header: " AMS r126 · dip67 · up 1h40            ● running · 10:01 PM · SOL $59.79"
func (m *Model) header(w int) string {
	t, b, g := m.th, m.board, m.g
	sep := t.Dim.Render(" " + g.Dot + " ")
	left := " " + t.B.Render(fmt.Sprintf("%s r%d", b.Region, b.Run))
	if !b.HasRun {
		left = " " + t.B.Render("run")
	}
	if b.Build != "" {
		left += sep + t.Lbl.Render(b.Build)
	}
	if b.HasUp {
		left += sep + t.Lbl.Render("up "+dur(b.Up))
	}
	var st string
	switch b.Status {
	case "RUNNING":
		st = t.Good.Render(g.Live) + " " + t.Val.Render("running")
	case "ENDED":
		st = t.Dim.Render(g.Off) + " " + t.Lbl.Render("ended")
	case "STOPPING", "WAITING":
		st = t.Warn.Render(g.Log) + " " + t.Warn.Render(strings.ToLower(b.Status))
	default:
		st = t.Warn.Render(g.Need) + " " + t.Warn.Render(strings.ToLower(b.Status))
	}
	right := st + sep + t.Val.Render(core.T12(b.NowNS, false))
	if b.Price > 0 {
		right += sep + t.Lbl.Render("SOL ") + t.Val.Render("$"+core.FC(b.Price, 2))
	}
	right += " "
	if sw(left)+sw(right) > w {
		right = st + " "
	}
	return lr(left, right, w)
}

func (m *Model) tabsLine(w int) string {
	t := m.th
	var parts []string
	for i, n := range tabNames {
		s := fmt.Sprintf(" %d %s ", i+1, n)
		if w < 60 {
			s = fmt.Sprintf(" %d %s ", i+1, n[:min(3, len(n))])
		}
		if i == m.tab {
			parts = append(parts, t.TabOn.Render(s))
		} else {
			parts = append(parts, t.TabOff.Render(s))
		}
	}
	return fit(" "+strings.Join(parts, " "), w)
}

func (m *Model) footer(w int) string {
	t := m.th
	var keys string
	switch {
	case m.showHelp:
		keys = "any key closes"
	case m.searching:
		keys = "find mint: " + m.query + "▏  enter keep · esc clear"
	case m.tab == 1 && m.detail:
		keys = "esc back · ↑/↓ next trade · c copy mint · q quit"
	case m.tab == 1:
		keys = fmt.Sprintf("↑/↓ select · enter details · o sort (%s) · f filter (%s) · / find · c copy · ? help · q quit", sortNames[m.tSort], filterNames[m.tFilter])
	case m.tab == 4:
		keys = "f all/important · w wrap · ↑/↓ scroll · end follow · 1-5 tabs · q quit"
	default:
		keys = "1-5 tabs · ↑/↓ scroll · ? help · q quit"
	}
	right := ""
	if m.flash != "" && m.now().Sub(m.flashAt) < 4e9 {
		right = t.Acc.Render(m.flash) + " "
	}
	return lr(" "+t.Key.Render(cutTo(keys, max(10, w-sw(right)-2))), right, w)
}

// ---------------------------------------------------------------------------------------------------------- NOW

func (m *Model) modeCell(mode string) string {
	t, g := m.th, m.g
	switch mode {
	case "LIVE":
		return t.Good.Render(g.Live) + " " + t.Val.Render("LIVE")
	case "PROBE":
		return t.Warn.Render(g.Live) + " " + t.Warn.Render("PROBE")
	case "LOG":
		return t.Acc.Render(g.Log) + " " + t.Lbl.Render("LOG")
	}
	return t.Dim.Render(g.Off + " OFF")
}

func (m *Model) now0(w int) []string {
	t, b, g := m.th, m.board, m.g
	var ls []string
	wide := w >= 76
	sep := t.Dim.Render("    " + g.Dot + "    ")
	if !wide {
		sep = t.Dim.Render(" " + g.Dot + " ")
	}
	// NET line
	net := t.Lbl.Render("NET  ") + t.Money(b.NET, true, true).Render(sol(b.NET)+" "+g.Sol)
	if b.HasPerHr {
		net += "   " + money(t, int64(b.PerHour)).Render(sol(int64(b.PerHour))+"/h")
	}
	win := ""
	if b.Closed > 0 {
		win = t.Lbl.Render("win ") + t.Val.Render(fmt.Sprintf("%.0f%%", float64(b.Wins)/float64(b.Closed)*100)) + t.Lbl.Render(fmt.Sprintf(" of %d", b.Closed))
		if b.HasNorm {
			win += t.Dim.Render(fmt.Sprintf("   (normal %.0f%%)", b.Normal*100))
		}
	} else {
		win = t.Lbl.Render("no closed trades yet")
	}
	mkt := ""
	switch b.Market {
	case "ok":
		mkt = t.Lbl.Render("market ") + t.Good.Render(g.Live) + t.Val.Render(" ok")
	case "weak":
		mkt = t.Lbl.Render("market ") + t.Warn.Render(g.Log) + t.Warn.Render(" weak")
	case "quiet":
		mkt = t.Lbl.Render("market ") + t.Dim.Render(g.Off) + t.Lbl.Render(" quiet")
	}
	switch {
	case w >= 116:
		ls = append(ls, lr("  "+padR(net, 36)+padR(win, 38), mkt+" ", w))
	case sw(net)+sw(win)+sw(mkt)+10 <= w:
		ls = append(ls, "  "+net+"    "+win+"    "+mkt)
	default:
		ls = append(ls, " "+net)
		ls = append(ls, " "+win+"  "+mkt)
	}
	// limits line
	var lim []string
	kl, ll, aw := "kill switch  ", "profit lock  ", " "+g.Sol+" away"
	if w < 76 {
		kl, ll, aw = "kill ", "lock ", " away"
	}
	if b.HasKill {
		st := t.Val
		if b.KillDist < 0.15e9 {
			st = t.Bad
		}
		lim = append(lim, t.Lbl.Render(kl)+st.Render(core.Sol(b.KillDist, true, 2, false)+aw))
	}
	if b.HasLock {
		if b.LockFire {
			lim = append(lim, t.Bad.Render("profit lock FIRED"))
		} else {
			lim = append(lim, t.Lbl.Render(ll)+t.Val.Render(core.Sol(b.LockDist, true, 2, false)+aw))
		}
	}
	if b.HasPeak {
		lim = append(lim, t.Lbl.Render("peak ")+money(t, b.Peak).Render(sol(b.Peak)))
	}
	if len(lim) > 0 {
		ls = append(ls, "  "+strings.Join(lim, sep))
	}
	ls = append(ls, "")
	// NEEDS YOU
	if len(b.Needs) == 0 {
		ls = append(ls, " "+t.AccB.Render("NEEDS YOU")+"   "+t.Good.Render(g.Need+" none"))
	} else {
		ls = append(ls, " "+t.AccB.Render("NEEDS YOU")+"   "+t.Bad.Render(fmt.Sprintf("%s %d", g.Need, len(b.Needs))))
		for _, n := range b.Needs {
			st := t.Warn
			if n.Sev == "bad" {
				st = t.Bad
			}
			ls = append(ls, "   "+st.Render(g.Need)+" "+st.Render(cutTo(n.Text, w-6)))
		}
	}
	ls = append(ls, "")
	arms := m.armsLines(w, false)
	last := m.lastTrades(w)
	// a short screen: the log / paper arms in a grid, so the last trades keep some room
	if m.h > 0 && len(ls)+len(arms)+1+min(len(last), 6) > m.h-3 {
		arms = m.armsLines(w, true)
	}
	ls = append(ls, arms...)
	ls = append(ls, "")
	ls = append(ls, last...)
	return ls
}

// armCell: a compact log arm ("◐ HM1 14w +0.125").
func (m *Model) armCell(a mon2.ArmRow) string {
	t, g := m.th, m.g
	icon := t.Acc.Render(g.Log)
	if a.Mode == "OFF" {
		icon = t.Dim.Render(g.Off)
	}
	val := t.Dim.Render(g.Dash)
	if a.HasPaper {
		val = moneyF(t, a.Paper).Render(solF(a.Paper))
	}
	cnt := ""
	if a.HasWould {
		cnt = fmt.Sprintf("%dw", a.Would)
	}
	if m.w > 0 && m.w < 60 {
		return icon + " " + t.Val.Render(padR(a.Name, 5)) + t.Lbl.Render(padL(cnt, 5)) + " " + padL(val, 6)
	}
	return icon + " " + t.Val.Render(padR(a.Name, 6)) + t.Lbl.Render(padL(cnt, 6)) + " " + padL(val, 7)
}

func (m *Model) armsLines(w int, grid bool) []string {
	t, b, g := m.th, m.board, m.g
	var ls []string
	if grid {
		hd := "  live " + g.Sol + " · log arms: paper fills (w) and paper " + g.Sol
		if w < 60 {
			hd = "  w = paper fills"
		}
		ls = append(ls, " "+t.AccB.Render("ARMS")+t.Lbl.Render(hd))
		var cells []string
		for _, a := range b.Arms {
			if a.Mode == "LIVE" || a.Mode == "PROBE" {
				st := t.Good.Render(g.Live)
				if a.Mode == "PROBE" {
					st = t.Warn.Render(g.Live)
				}
				val := t.Dim.Render(g.Dash)
				if a.HasLive {
					val = money(t, a.Live).Render(sol(a.Live))
				}
				ls = append(ls, cutTo("  "+st+" "+t.Val.Render(padR(a.Name, 7))+t.Val.Render(padR(a.Count, 18))+padL(val, 8)+"  "+t.Warn.Render(a.Status), w))
				continue
			}
			cells = append(cells, m.armCell(a))
		}
		cw := 0
		for _, c := range cells {
			cw = max(cw, sw(c))
		}
		per := max(1, (w-2)/(cw+2))
		for i := 0; i < len(cells); i += per {
			row := "  "
			for j := i; j < i+per && j < len(cells); j++ {
				row += padR(cells[j], cw) + "  "
			}
			ls = append(ls, cutTo(strings.TrimRight(row, " "), w))
		}
		if len(b.ArmsOff) > 0 {
			ls = append(ls, "  "+t.Dim.Render(g.Off+" off: "+strings.Join(b.ArmsOff, ", ")))
		}
		return ls
	}
	if w >= 76 {
		ls = append(ls, " "+t.AccB.Render(padR("ARMS", 19))+t.Lbl.Render(padR("mode", 9)+padR("this run", 17)+padL("live "+g.Sol, 9)+padL("paper "+g.Sol, 11)+"   status"))
		for _, a := range b.Arms {
			name := a.Name
			if a.Desc != "" && w >= 90 {
				name += " " + a.Desc
			}
			live, paper := t.Dim.Render(padL(g.Dash, 9)), t.Dim.Render(padL(g.Dash, 11))
			if a.HasLive {
				live = money(t, a.Live).Render(padL(sol(a.Live), 9))
			}
			if a.HasPaper {
				paper = moneyF(t, a.Paper).Render(padL(solF(a.Paper), 11))
			}
			st := a.Status
			sts := t.Lbl
			if strings.HasPrefix(st, "stopped") {
				sts = t.Warn
			}
			l := "  " + t.Val.Render(fit(name, 17)) + " " + padR(m.modeCell(a.Mode), 9) + t.Val.Render(padR(a.Count, 17)) + live + paper + "   " + sts.Render(st)
			ls = append(ls, cutTo(l, w))
		}
	} else {
		ls = append(ls, " "+t.AccB.Render("ARMS")+t.Lbl.Render("  live / paper "+g.Sol))
		for _, a := range b.Arms {
			icon := t.Dim.Render(g.Off)
			switch a.Mode {
			case "LIVE":
				icon = t.Good.Render(g.Live)
			case "PROBE":
				icon = t.Warn.Render(g.Live)
			case "LOG":
				icon = t.Acc.Render(g.Log)
			}
			cnt := strings.ReplaceAll(strings.ReplaceAll(a.Count, " fills ", "f "), " would", "w")
			val := ""
			switch {
			case a.HasLive:
				val = money(t, a.Live).Render(sol(a.Live))
			case a.HasPaper:
				val = moneyF(t, a.Paper).Render(solF(a.Paper)) + t.Dim.Render("p")
			}
			ls = append(ls, cutTo("  "+icon+" "+t.Val.Render(padR(a.Name, 7))+t.Val.Render(padR(cnt, 11))+padL(val, 9)+" "+t.Warn.Render(a.Status), w))
		}
	}
	if len(b.ArmsOff) > 0 {
		ls = append(ls, "  "+t.Dim.Render(g.Off+" off, no records: "+strings.Join(b.ArmsOff, ", ")))
	}
	return ls
}

func (m *Model) lastTrades(w int) []string {
	t, b, g := m.th, m.board, m.g
	var ls []string
	wide := w >= 76
	if wide {
		ls = append(ls, " "+t.AccB.Render(padR("LAST TRADES", 45))+t.Lbl.Render("why"))
	} else {
		ls = append(ls, " "+t.AccB.Render("LAST TRADES"))
	}
	if len(b.Trades) == 0 {
		ls = append(ls, "  "+t.Lbl.Render("no trades yet"))
		return ls
	}
	for i, r := range b.Trades {
		if i >= 12 {
			break
		}
		tm := strings.TrimSuffix(strings.TrimSuffix(core.T12(float64(r.T), false), " AM"), " PM")
		pnl, pc := t.Dim.Render(padL("open", 8)), padL("", 5)
		if r.HasPnl {
			pnl = money(t, r.Pnl).Render(padL(sol(r.Pnl), 8))
			pc = money(t, r.Pnl).Render(padL(pct(r.Pct), 5))
		}
		why := t.Lbl.Render(r.Why)
		if r.Alert {
			why = t.Warn.Render(g.Need + " " + r.Why)
		}
		if wide {
			l := "  " + t.Lbl.Render(padL(tm, 5)) + "  " + t.Acc.Render(padR(r.Kind, 4)) + t.Val.Render(padR(core.Short(r.Mint, 8), 9)) + "  " + pnl + " " + pc + "   " + why
			ls = append(ls, cutTo(l, w))
		} else {
			l := " " + t.Lbl.Render(padL(tm, 5)) + " " + t.Acc.Render(padR(r.Kind, 3)) + t.Val.Render(padR(core.Short(r.Mint, 6), 7)) + pnl + " " + why
			ls = append(ls, cutTo(l, w))
		}
	}
	return ls
}

// ---------------------------------------------------------------------------------------------------------- TRADES

func (m *Model) trades(w, bh int) string {
	t, g := m.th, m.g
	rows := m.rows
	if m.detail {
		return m.detailFull(w, bh)
	}
	head := " " + t.AccB.Render("TRADES") + t.Lbl.Render(fmt.Sprintf("  %d", len(rows)))
	if filterNames[m.tFilter] != "all" {
		head += t.Acc.Render("  " + filterNames[m.tFilter])
	}
	if m.query != "" {
		head += t.Acc.Render("  find " + m.query)
	}
	head += t.Dim.Render("  sorted by " + sortNames[m.tSort])
	// the DETAIL pane under the table when there is room
	paneH := 0
	if bh >= 18 && len(rows) > 0 {
		paneH = min(10, bh/3+1)
	}
	tableH := bh - 2 - paneH
	wide := w >= 100
	mid := w >= 70
	var hdr string
	switch {
	case wide:
		hdr = padR("   time", 12) + padR("arm", 6) + padR("token", 10) + padL(g.Sol, 9) + padL("%", 6) + "  " + padR("lane", 11) + padL("tx", 4) + "  " + padR("whale", 9) + padL("n", 4) + padL("net "+g.Sol, 9) + "   why"
	case mid:
		hdr = padR("   time", 10) + padR("arm", 5) + padR("token", 9) + padL(g.Sol, 8) + padL("%", 5) + "  " + padR("lane", 10) + padL("tx", 4) + "   why"
	default:
		hdr = padR("  time", 7) + padR("arm", 4) + padR("token", 7) + padL(g.Sol, 8) + "  why"
	}
	ls := []string{head, t.Lbl.Render(cutTo(hdr, w))}
	if len(rows) == 0 {
		ls = append(ls, "  "+t.Lbl.Render("no trades"))
		return strings.Join(ls, "\n")
	}
	m.tSel = max(0, min(m.tSel, len(rows)-1))
	if m.tSel < m.tTop {
		m.tTop = m.tSel
	}
	if m.tSel >= m.tTop+tableH {
		m.tTop = m.tSel - tableH + 1
	}
	m.tTop = max(0, min(m.tTop, max(0, len(rows)-tableH)))
	for i := m.tTop; i < len(rows) && i < m.tTop+tableH; i++ {
		r := rows[i]
		tm := core.T12(float64(r.T), false)
		pnl, pc := padL("open", 8), padL("", 5)
		ps := t.Dim
		if r.HasPnl {
			pnl, pc, ps = padL(sol(r.Pnl), 8), padL(pct(r.Pct), 5), money(t, r.Pnl)
		}
		tx := g.Dash
		if r.HasTx {
			tx = fmt.Sprint(r.TxBehind)
		}
		why := r.Why
		if r.Alert {
			why = g.Need + " " + why
		}
		var l string
		switch {
		case wide:
			wh, wn, wnet := "", "", ""
			if r.Whale != "" {
				wh = core.Short(r.Whale, 8)
			}
			if r.HasWh {
				wn, wnet = fmt.Sprint(r.WhN), core.FS(r.WhSum, 3)
			}
			l = padR(tm, 9) + padR(r.Kind, 6) + padR(core.Short(r.Mint, 8), 10) + ps.Render(padL(pnl, 9)+padL(pc, 6)) + "  " + padR(r.Lane, 11) + padL(tx, 4) + "  " + padR(wh, 9) + padL(wn, 4) + padL(wnet, 9) + "   " + why
		case mid:
			l = padR(tm, 7) + padR(r.Kind, 5) + padR(core.Short(r.Mint, 8), 9) + ps.Render(pnl+padL(pc, 5)) + "  " + padR(r.Lane, 10) + padL(tx, 4) + "   " + why
		default:
			tm = strings.TrimSuffix(strings.TrimSuffix(tm, " AM"), " PM")
			l = padR(tm, 5) + padR(r.Kind, 4) + padR(core.Short(r.Mint, 6), 7) + ps.Render(pnl) + "  " + why
		}
		mark := "   "
		if i == m.tSel {
			mark = " " + g.Sel + " "
			l = t.Sel.Render(fit(mark+stripStyle(l), w))
		} else {
			l = mark + l
		}
		ls = append(ls, cutTo(l, w))
	}
	out := block(strings.Join(ls, "\n"), w, bh-paneH)
	if paneH > 0 {
		out += "\n" + block(strings.Join(m.detailLines(w, rows[m.tSel], true), "\n"), w, paneH)
	}
	return out
}

func stripStyle(s string) string { return ansiStrip(s) }

func (m *Model) detailLines(w int, r mon2.TradeRow, pane bool) []string {
	t, g := m.th, m.g
	var ls []string
	if pane {
		ls = append(ls, t.Dim.Render(strings.Repeat("─", w)))
	}
	head := "  " + t.B.Render(core.Short(r.Mint, 8)) + t.Lbl.Render("  "+g.Dot+"  ") + t.Acc.Render(r.Kind)
	if r.HasPnl {
		head += t.Lbl.Render(" "+g.Dot+" ") + money(t, r.Pnl).Render(sol(r.Pnl)+" "+g.Sol)
	} else {
		head += t.Lbl.Render(" · open")
	}
	head += t.Dim.Render("   " + core.T12Date(float64(r.T), true))
	ls = append(ls, cutTo(head, w))
	for _, d := range r.Detail {
		st := t.Val
		if d.Label == "after" && r.Alert {
			st = t.Warn
		}
		for i, part := range wrapPlain(d.Text, max(10, w-12)) {
			lbl := padR(d.Label, 9)
			if i > 0 {
				lbl = padR("", 9)
			}
			ls = append(ls, cutTo("  "+t.Lbl.Render(lbl)+st.Render(part), w))
		}
	}
	return ls
}

// wrapPlain: plain text in lines of at most w cells (at spaces).
func wrapPlain(s string, w int) []string {
	if sw(s) <= w {
		return []string{s}
	}
	var out []string
	line := ""
	for _, word := range strings.Fields(s) {
		if line != "" && sw(line)+1+sw(word) > w {
			out = append(out, line)
			line = word
			continue
		}
		if line == "" {
			line = word
		} else {
			line += " " + word
		}
	}
	if line != "" {
		out = append(out, line)
	}
	return out
}

func (m *Model) detailFull(w, bh int) string {
	t := m.th
	r := m.selRow()
	if r == nil {
		return ""
	}
	ls := m.detailLines(w, *r, false)
	long := func(lbl, s string) {
		for i := 0; i < len(s) || i == 0; i += max(10, w-12) {
			l := padR("", 9)
			if i == 0 {
				l = padR(lbl, 9)
			}
			ls = append(ls, "  "+t.Lbl.Render(l)+t.Val.Render(s[i:min(len(s), i+max(10, w-12))]))
		}
	}
	ls = append(ls, "")
	long("mint", r.Mint)
	long("gmgn", "https://gmgn.ai/sol/token/"+r.Mint)
	if r.Whale != "" {
		long("whale", r.Whale)
	}
	return strings.Join(ls, "\n")
}

// ---------------------------------------------------------------------------------------------------------- FILTERS

func (m *Model) verdictIcon(v string) string {
	t, g := m.th, m.g
	switch v {
	case "earning":
		return t.Good.Render(g.Earn)
	case "costing":
		return t.Bad.Render(g.Cost)
	case "none":
		return t.Dim.Render(g.Dot)
	}
	return t.Lbl.Render(g.Neutral)
}

func (m *Model) filters(w int) []string {
	t, b, g := m.th, m.board, m.g
	F := b.Filters
	var ls []string
	wide := w >= 80
	row := func(r mon2.FiltRow) string {
		saved := t.Dim.Render(padL(g.Dash, 9))
		src := ""
		if r.HasSave {
			saved = moneyF(t, r.Saved).Render(padL(solF(r.Saved), 9))
			src = r.Src
		}
		if wide {
			return cutTo("  "+m.verdictIcon(r.Verdict)+" "+t.Val.Render(fit(r.Name, 15))+t.Val.Render(padL(ic(int64(r.Blocked)), 8))+"  "+saved+" "+t.Dim.Render(padR(src, 6))+t.Lbl.Render(r.Note), w)
		}
		return cutTo(" "+m.verdictIcon(r.Verdict)+" "+t.Val.Render(fit(r.Name, 12))+t.Val.Render(padL(ic(int64(r.Blocked)), 6))+saved+" "+t.Dim.Render(src), w)
	}
	hdr := func(title, sub string) string {
		if wide {
			return " " + t.AccB.Render(padR(title, 18)) + t.Lbl.Render(padL("blocked", 8)+"  "+padL("saved "+g.Sol, 9)+"        "+sub)
		}
		return " " + t.AccB.Render(padR(title, 15)) + t.Lbl.Render(padL("blk", 6)+padL("saved", 9))
	}
	ls = append(ls, hdr("LIVE", "blocking (saved = calibrated paper)"))
	if len(F.Live) == 0 {
		ls = append(ls, "  "+t.Lbl.Render("nothing blocked yet"))
	}
	for _, r := range F.Live {
		ls = append(ls, row(r))
	}
	ls = append(ls, "")
	ls = append(ls, hdr("LOG", "would block, scored on real fills"))
	if len(F.Log) == 0 {
		ls = append(ls, "  "+t.Lbl.Render("nothing flagged yet"))
	}
	for _, r := range F.Log {
		ls = append(ls, row(r))
	}
	if len(F.Quiet) > 0 {
		ls = append(ls, "")
		ls = append(ls, wrap("  "+t.Dim.Render("nothing blocked yet: "+strings.Join(F.Quiet, ", ")), w, "    ")...)
	}
	ls = append(ls, "")
	tot := "  " + t.Lbl.Render("LIVE total ") + moneyF(t, F.LiveTot).Render(solF(F.LiveTot)+" "+g.Sol) + t.Dim.Render(" "+F.LiveTotSrc) +
		t.Lbl.Render(fmt.Sprintf(" (%s blocked)", ic(int64(F.LiveBlocked))))
	tot2 := "  " + t.Lbl.Render("LOG total ") + moneyF(t, F.LogTot).Render(solF(F.LogTot)+" "+g.Sol) + t.Dim.Render(" real") + t.Lbl.Render(fmt.Sprintf(" (%d fills)", F.LogBlocked))
	if wide {
		ls = append(ls, cutTo(tot+t.Dim.Render("   "+g.Dot+" ")+strings.TrimPrefix(tot2, "  "), w))
	} else {
		ls = append(ls, tot, tot2)
	}
	if F.Blocklist != "" {
		ls = append(ls, wrap("  "+t.Lbl.Render("blocklist ")+t.Val.Render(F.Blocklist), w, "    ")...)
	}
	ls = append(ls, "  "+t.Dim.Render(g.Earn+" saved money  "+g.Neutral+" about even  "+g.Cost+" cost money  (saved = what its blocks would have lost)"))
	return ls
}

// wrap splits a styled line at the width (plain words; continuation lines indented).
func wrap(s string, w int, ind string) []string {
	if sw(s) <= w {
		return []string{s}
	}
	plain := ansiStrip(s)
	var out []string
	line := ""
	for _, word := range strings.Fields(plain) {
		if line != "" && sw(line)+1+sw(word) > w {
			out = append(out, line)
			line = ind + word
			continue
		}
		if line == "" {
			line = "  " + word
		} else {
			line += " " + word
		}
	}
	if line != "" {
		out = append(out, line)
	}
	return out
}

// ---------------------------------------------------------------------------------------------------------- OTHER

func (m *Model) other(w int) []string {
	t, b, g := m.th, m.board, m.g
	var ls []string
	wide := w >= 70
	if wide {
		ls = append(ls, " "+t.AccB.Render(padR("LANES", 14))+t.Lbl.Render(padL("tries", 8)+padL("landed", 9)+padL("tx behind", 11)+padL("fills", 7)+padL(g.Sol, 9)))
	} else {
		ls = append(ls, " "+t.AccB.Render(padR("LANES", 11))+t.Lbl.Render(padL("tries", 7)+padL("land", 7)+padL("tx", 5)+padL("fill", 5)+padL(g.Sol, 8)))
	}
	if len(b.Lanes) == 0 {
		ls = append(ls, "  "+t.Lbl.Render("no tries yet"))
	}
	for _, l := range b.Lanes {
		landed := g.Dash
		lst := t.Val
		if l.Landed >= 0 {
			landed = fmt.Sprintf("%.1f%%", l.Landed*100)
			if l.Landed >= 0.9995 {
				landed = "100%"
			}
			if l.Landed < 0.9 {
				lst = t.Warn
			}
		}
		tx := g.Dash
		if l.HasTx {
			tx = core.G0(l.TxBehind)
		}
		name := shortLane2(l.Lane)
		if l.Alert {
			name = g.Need + " " + name
		}
		pn := t.Dim.Render(g.Dash)
		if l.Fills > 0 {
			pn = money(t, l.Pnl).Render(sol(l.Pnl))
		}
		if wide {
			ls = append(ls, cutTo("  "+t.Val.Render(padR(name, 13))+t.Val.Render(padL(ic(l.Tries), 8))+lst.Render(padL(landed, 9))+t.Val.Render(padL(tx, 11))+t.Val.Render(padL(fmt.Sprint(l.Fills), 7))+padL(pn, 9), w))
		} else {
			ls = append(ls, cutTo("  "+t.Val.Render(padR(name, 10))+t.Val.Render(padL(ic(l.Tries), 7))+lst.Render(padL(landed, 7))+t.Val.Render(padL(tx, 5))+t.Val.Render(padL(fmt.Sprint(l.Fills), 5))+padL(pn, 8), w))
		}
	}
	if len(b.Lanes) > 0 {
		ls = append(ls, "  "+t.Dim.Render("landed = tries seen on chain · tx behind = median transactions ahead of our fills in their slot"))
	}
	ls = append(ls, "")
	if len(b.Side) == 0 {
		ls = append(ls, "  "+t.Dim.Render("FRA / FLASH / PAYOUT: pass --fra-file, --flash-file, --payout-log"))
	}
	for _, s := range b.Side {
		st := t.Val
		switch s.Sev {
		case "warn":
			st = t.Warn
		case "bad":
			st = t.Bad
		}
		ls = append(ls, wrap(" "+t.AccB.Render(padR(s.Name, 10))+st.Render(s.Text), w, "           ")...)
	}
	return ls
}

func shortLane2(p string) string {
	p = strings.TrimSuffix(p, "-ps")
	if p == "speedlanding" {
		return "speedland"
	}
	return p
}

// ---------------------------------------------------------------------------------------------------------- help

func (m *Model) help(w, bh int) string {
	t, g := m.th, m.g
	ls := []string{
		" " + t.AccB.Render("dipmon v2") + t.Lbl.Render("  "+m.opt.Version+" · read-only"),
		"",
		" " + t.AccB.Render("TABS"),
		"  " + t.Key.Render("1 NOW") + t.Lbl.Render("      NET (realized + rent back - failed tries, = dipmon v1's RUN P&L), limits, what needs you, every arm, the last trades"),
		"  " + t.Key.Render("2 TRADES") + t.Lbl.Render("   every position: ↑/↓ select, enter details, o / O sort, f filter, / find a mint, c copy the mint"),
		"  " + t.Key.Render("3 FILTERS") + t.Lbl.Render("  LIVE filters (blocking) and LOG filters (would block), what each saved or cost"),
		"  " + t.Key.Render("4 OTHER") + t.Lbl.Render("    send lanes, FRA, FLASH, the payout bot, the preloads"),
		"  " + t.Key.Render("5 LOG") + t.Lbl.Render("      the engine log (dipmon v1's tab: f all / important, w wrap)"),
		"",
		" " + t.AccB.Render("ICONS"),
		"  " + t.Good.Render(g.Live) + t.Lbl.Render(" live   ") + t.Acc.Render(g.Log) + t.Lbl.Render(" log / paper   ") + t.Dim.Render(g.Off) + t.Lbl.Render(" off   ") +
			t.Warn.Render(g.Need) + t.Lbl.Render(" needs you   ") + t.Good.Render(g.Earn) + t.Lbl.Render(" earning   ") + t.Lbl.Render(g.Neutral+" neutral   ") + t.Bad.Render(g.Cost) + t.Lbl.Render(" costing"),
		"",
		" " + t.AccB.Render("PAPER " + g.Sol),
		"  " + t.Lbl.Render("log arms: the paper at row 10 with followers x0.8, minus the would-send tries (MH1: pnl x0.8 - 6 tries @ 10,500; BT: row 20 net;"),
		"  " + t.Lbl.Render("WF1: row 15 net; LR1: the S30 cal sum; GD: row s30). Paper is never part of NET."),
		"",
		" " + t.AccB.Render("KEYS") + t.Lbl.Render("  1-5 / tab tabs · ↑/↓ pgup/pgdn home/end scroll · M mouse · q quit"),
	}
	if ck := m.L.Checkpoint(); ck != nil && ck.Path != "" {
		s := "  " + t.Dim.Render("checkpoint "+ck.Path)
		if m.L.Resumed {
			s += t.Dim.Render(fmt.Sprintf(" · resumed at %s MB (%d ms)", core.FC(float64(m.L.ResumeAt)/1e6, 0), ck.LoadMs))
		}
		ls = append(ls, "", s)
	}
	return block(strings.Join(ls, "\n"), w, bh)
}
