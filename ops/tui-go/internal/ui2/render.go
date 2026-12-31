package ui2

import (
	"fmt"
	"strings"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
)

// render draws the whole screen at w x h: v1's header, v1's tab bar with the five tabs, the tab's body, v1's footer
// (the alerts strip and the keys).
func (m *Model) render(w, h int) string {
	t := m.th
	if w < 40 || h < 10 {
		return block(t.Warn.Render("terminal too small")+"\n"+t.Lbl.Render(fmt.Sprintf("need 40x10, have %dx%d", w, h)), w, h)
	}
	if m.loading || m.board == nil {
		_, tot := m.L.Progress()
		return m.kit.Splash(w, h, tot)
	}
	head := m.kit.Header(w, h)
	tabs := m.kit.TabBar(w, tabNames, m.tab, m.tab == tabTrades && m.detail)
	bh := h - strings.Count(head, "\n") - 1 - 1 - 2
	var body string
	switch {
	case m.showHelp:
		body = m.help(w, bh)
	case m.tab == tabNow && w < 70: // phones: the whole NOW, scrolled
		body = m.scrolled(strings.Split(m.kit.Now(w, bh), "\n"), bh)
	case m.tab == tabNow:
		body = m.kit.Now(w, bh)
	case m.tab == tabTrades && m.detail:
		body = m.detailFull(w, bh)
	case m.tab == tabTrades:
		body = m.kit.Trades(w, bh, m.detailLines)
	case m.tab == tabArms:
		m.armSel = max(0, min(m.armSel, m.kit.ArmsN()-1))
		var y0 int
		body, y0 = m.kit.Arms(w, bh, m.armSel, &m.armTop)
		m.armY = strings.Count(head, "\n") + 2 + y0
	case m.tab == tabFilters:
		body = m.scrolled(m.kit.Filters(w), bh)
	case m.tab == tabOther:
		body = m.scrolled(m.kit.Other(w), bh)
	default:
		body = m.logv.View(w, bh)
	}
	frame := head + "\n" + tabs + "\n" + block(body, w, bh) + "\n" + m.footer(w)
	return m.kit.Fold(frame)
}

// scrolled shows the lines from the tab's scroll offset (clamped so the last page stays full).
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
		ls = append(ls[:bh-1:bh-1], m.th.Dim.Render(fmt.Sprintf("  %s %d more (↓ / pgdown)", m.g.Need, len(ls)-(bh-1))))
	}
	return strings.Join(ls, "\n")
}

// footer: v1's alerts strip and the current tab's keys.
func (m *Model) footer(w int) string {
	var keys [][2]string
	switch {
	case m.showHelp:
		keys = [][2]string{{"any key", "closes"}}
	case m.tab == tabTrades && m.detail:
		keys = [][2]string{{"esc", "back"}, {"↑/↓", "next trade"}, {"c", "copy mint"}, {"q", "quit"}}
	case m.tab == tabTrades:
		keys = [][2]string{{"↑/↓", "select"}, {"enter", "details"}, {"o/O", "sort"}, {"f", "filter"}, {"t", "skips"}, {"x", "flagged by"},
			{"/", "find"}, {"c", "copy"}, {"1-6", "tabs"}, {"?", "help"}, {"q", "quit"}}
	case m.tab == tabArms && m.kit.HasPaper70(): // dip70: p switches the new paper and the old one
		pk := "old paper"
		if !m.kit.NewPaper() {
			pk = "new paper"
		}
		keys = [][2]string{{"↑/↓", "select an arm"}, {"enter", "its trades"}, {"p", pk}, {"s", "money lines"}, {"M", "mouse"}, {"1-6", "tabs"}, {"?", "help"}, {"q", "quit"}}
	case m.tab == tabArms:
		keys = [][2]string{{"↑/↓", "select an arm"}, {"enter", "its trades"}, {"s", "money lines"}, {"M", "mouse"}, {"1-6", "tabs"}, {"?", "help"}, {"q", "quit"}}
	case m.tab == tabLog:
		keys = [][2]string{{"f", "all/important"}, {"w", "wrap"}, {"↑/↓", "scroll"}, {"end", "follow"}, {"1-6", "tabs"}, {"q", "quit"}}
	case m.tab == tabNow:
		keys = [][2]string{{"1-6", "tabs"}, {"enter", "newest trade"}, {"M", "mouse"}, {"?", "help"}, {"q", "quit"}}
	default:
		keys = [][2]string{{"1-6", "tabs"}, {"↑/↓", "scroll"}, {"M", "mouse"}, {"?", "help"}, {"q", "quit"}}
	}
	note := m.kit.Flash()
	if m.flash != "" && m.now().Sub(m.flashAt) < 4e9 {
		note = m.th.Good.Render(m.flash)
	}
	if note == "" && m.tab == tabTrades && !m.detail { // the selected trade's why on the status line
		if why, alert := m.kit.SelectedWhy(); why != "" {
			st := m.th.Lbl
			if alert {
				st = m.th.Warn
			}
			note = st.Render(cutTo(why, max(10, w/3)))
		}
	}
	snd := m.opt.Sound
	if snd == "" {
		snd = "all"
	}
	return m.kit.Footer(w, keys, note, snd, m.opt.Interval)
}

// detailLines: the DETAIL pane's lines of a trade (a label column, the text wrapped to w).
func (m *Model) detailLines(r *mon2.TradeRow, w int) []string {
	t, g := m.th, m.g
	var ls []string
	head := t.B.Render(core.Short(r.Mint, 8)) + t.Lbl.Render("  "+g.Dot+"  ") + t.Acc.Render(r.Kind)
	if r.HasPnl {
		head += t.Lbl.Render(" "+g.Dot+" ") + money(t, r.Pnl).Render(sol(r.Pnl)+" "+g.Sol)
	} else {
		head += t.Lbl.Render(" · open")
	}
	head += t.Dim.Render("   " + core.T12Date(float64(r.T), true))
	ls = append(ls, cutTo(head, w))
	if r.Why != "" {
		st := t.Val
		why := r.Why
		if r.Alert {
			st, why = t.Warn, g.Need+" "+why
		}
		ls = append(ls, cutTo(t.Lbl.Render(padR("why", 9))+st.Render(why), w))
	}
	for _, d := range r.Detail {
		st := t.Val
		if d.Label == "after" && r.Alert {
			st = t.Warn
		}
		for i, part := range wrapPlain(d.Text, max(10, w-10)) {
			lbl := padR(d.Label, 9)
			if i > 0 {
				lbl = padR("", 9)
			}
			ls = append(ls, cutTo(t.Lbl.Render(lbl)+st.Render(part), w))
		}
	}
	return ls
}

// detailFull: the selected trade's details in a v1 panel, with the full mint, its GMGN link and the whale.
func (m *Model) detailFull(w, bh int) string {
	t := m.th
	r := m.kit.Selected()
	if r == nil {
		return ""
	}
	ls := m.detailLines(r, w-4)
	long := func(lbl, s string) {
		step := max(10, w-14)
		for i := 0; i < len(s) || i == 0; i += step {
			l := padR("", 9)
			if i == 0 {
				l = padR(lbl, 9)
			}
			ls = append(ls, t.Lbl.Render(l)+t.Val.Render(s[i:min(len(s), i+step)]))
		}
	}
	ls = append(ls, "")
	long("mint", r.Mint)
	long("gmgn", "https://gmgn.ai/sol/token/"+r.Mint)
	if r.Whale != "" {
		long("whale", r.Whale)
	}
	return m.kit.Panel("TRADE "+core.Short(r.Mint, 8), t.Lbl.Render("esc back"), strings.Join(ls, "\n"), w, min(bh, len(ls)+2))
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

// help: the tabs, the icons, how paper is made, the keys (in a v1 panel).
func (m *Model) help(w, bh int) string {
	t, g := m.th, m.g
	ls := []string{
		t.AccB.Render("dipmon v2") + t.Lbl.Render("  "+m.opt.Version+" · read-only · dipmon v1's look, the new content"),
		"",
		t.AccB.Render("TABS"),
		t.Key.Render("1 NOW") + t.Lbl.Render("      RUN P&L (NET = v1's RUN P&L), the run card, RUN + wallet, ARMS, NEEDS YOU / LANES / SAFETY / PRE-SEND, the P&L chart, the last trades + why"),
		t.Key.Render("2 TRADES") + t.Lbl.Render("   v1's Trades table + why; the DETAIL pane of the selected trade; enter: full details"),
		t.Key.Render("3 ARMS") + t.Lbl.Render("     every arm: the list (mode, live / paper SOL, its money line) and the selected arm's cards, chart, limits, stage, recent"),
		t.Key.Render("4 FILTERS") + t.Lbl.Render("  LIVE filters (blocking) and LOG filters (would block), the new names, what each saved or cost"),
		t.Key.Render("5 OTHER") + t.Lbl.Render("    send lanes, FRA, FLASH, the payout bot, the preloads"),
		t.Key.Render("6 LOG") + t.Lbl.Render("      the engine log (dipmon v1's tab: f all / important, w wrap)"),
		"",
		t.AccB.Render("ICONS"),
		t.Good.Render(g.Live) + t.Lbl.Render(" live   ") + t.Acc.Render(g.Log) + t.Lbl.Render(" log / paper   ") + t.Dim.Render(g.Off) + t.Lbl.Render(" off   ") +
			t.Warn.Render(g.Need) + t.Lbl.Render(" needs you   ") + t.Good.Render(g.Earn) + t.Lbl.Render(" earning   ") + t.Lbl.Render(g.Neutral+" neutral   ") + t.Bad.Render(g.Cost) + t.Lbl.Render(" costing"),
		"",
		t.AccB.Render("ARMS") + t.Lbl.Render("  the type after each name: (P) pre-send, tries sent before the trigger is seen · (R) reactive, sent after it · (F) filter · (?) unknown"),
		t.Lbl.Render("live arms: fills / wins and their SOL (v1's P&L BY ARM KIND, part of NET); log arms: w = paper fills, p = paper SOL (never in NET):"),
		t.Lbl.Render("row 10 x0.8 minus the would-send tries (MH1: pnl x0.8 - 6 tries @ 10,500; BT: row 20 net; WF1: row 15 net; LR1: S30 cal; GD: row s30)"),
		t.Lbl.Render("T2 / RA paper = their shadow on every trigger, row c, after the tip + 2 tx and the failed tries (T2: the journal's presend_* records;"),
		t.Lbl.Render("RA: the .obs.jsonl re-arm windows, --obs-file); armed live = the windows live armed too; live ÷ paper on those, paper sized to live"),
		t.Lbl.Render("MARKHOR POOLS: its own book, never in NET; the big digits = NET + it (the whole wallet; the kill switch and the lock read that). paper = notes"),
		t.Lbl.Render("SCH (dip69) paper = its would-windows' net at its size and at T2's; stage 0 / stage 1 lines from its sch_status, else counted"),
		"",
		t.AccB.Render("KEYS") + t.Lbl.Render("  1-6 / tab tabs · ↑/↓ pgup/pgdn home/end scroll / select · p old / new paper · M mouse · q quit"),
		"",
		t.AccB.Render("NEW PAPER") + t.Lbl.Render("  dip70's, the default when the run has it; p on ARMS shows the OLD paper above during the transition"),
		t.Lbl.Render("(shadow row c, RA obs, the arms' records), p again the new. The engine's paper_status per arm: paper ± σ,"),
		t.Lbl.Render("would-fills / paper fills, trust " + g.Earn + " ok / " + g.Cost + " drift / ~ rough / " + m.kit.G("≈", "=") + " borrowed / unsupported (the why, no number);"),
		t.Lbl.Render("live arms: the owner's bar (total within max(0.15 ◎, 20%) or 2σ, same sign and fill agreement ≥ ideal − 5,"),
		t.Lbl.Render("fill rate ±15%) and the drift alarm; any arm the engine lists gets a row"),
	}
	if ck := m.L.Checkpoint(); ck != nil && ck.Path != "" {
		s := t.Dim.Render("checkpoint " + ck.Path)
		if m.L.Resumed {
			s += t.Dim.Render(fmt.Sprintf(" · resumed at %s MB (%d ms)", core.FC(float64(m.L.ResumeAt)/1e6, 0), ck.LoadMs))
		}
		ls = append(ls, "", s)
	}
	var out []string
	for _, l := range ls {
		out = append(out, cutTo(l, w-4))
	}
	return m.kit.Panel("HELP", t.Lbl.Render("any key closes"), strings.Join(out, "\n"), w, min(bh, len(out)+2))
}
