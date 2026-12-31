package ui

// dipmon v2's ARMS tab in dipmon v1's look (owner 8 Dec: "a list on the left and a view on the right, something like
// dipview but for arms"): the arm list (mode icon, name, live / paper SOL, a sparkline of its money) and the selected
// arm's view (what it does, its mode and setup, the LIVE / PAPER cards with big digits, the cumulative P&L chart with
// both lines, its budgets as bars, the stage line of a staged test, its recent fills or paper records). Only dipmon v2
// calls this file.

import (
	"fmt"
	"math"
	"strings"

	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
)

// ArmsN: the number of arms on the ARMS tab.
func (x *V2) ArmsN() int {
	if x.b == nil {
		return 0
	}
	return len(x.b.ArmViews)
}

// ArmKey: the key and short name of arm i ("" = none).
func (x *V2) ArmKey(i int) (string, string) {
	if x.b == nil || i < 0 || i >= len(x.b.ArmViews) {
		return "", ""
	}
	return x.b.ArmViews[i].Key, x.b.ArmViews[i].Name
}

// SetArmFilter: TRADES shows only this arm's positions ("" = every arm).
func (x *V2) SetArmFilter(key, name string) {
	x.armKey, x.armName = key, name
	x.m.tradeSel, x.m.tradeTop = 0, 0
}

// ArmFilter: the TRADES arm filter ("" = none).
func (x *V2) ArmFilter() string { return x.armKey }

func (x *V2) modeIcon(a mon2.ArmView) string {
	m := x.m
	t := m.th
	if a.Held {
		return t.Warn.Render(m.g("▲", "!"))
	}
	switch a.Mode {
	case "LIVE":
		return t.Good.Render(m.g("●", "*"))
	case "PROBE":
		return t.Warn.Render(m.g("●", "*"))
	case "LOG", "DRY":
		return t.Warn.Render(m.g("◐", "o"))
	}
	return t.Dim.Render(m.g("○", "."))
}

// typeStyle: an arm type's style in the list (R stands out from the pre-send majority; "?" = a kind the monitor does not know).
func (x *V2) typeStyle(ty string) lipgloss.Style {
	t := x.m.th
	switch ty {
	case "P":
		return t.Lbl
	case "R":
		return t.Acc
	case "F":
		return t.Dim
	}
	return t.Warn
}

// typeLegend: "P pre-send · R reactive" (+ F filter / ? unknown when a row has one).
func (x *V2) typeLegend() string {
	sep := " " + x.m.g("·", "|") + " "
	l := "P pre-send" + sep + "R reactive"
	var f, q bool
	for _, a := range x.b.ArmViews {
		f = f || a.Type == "F"
		q = q || a.Type == "?" || a.Type == ""
	}
	if f {
		l += sep + "F filter"
	}
	if q {
		l += sep + "? unknown"
	}
	return l
}

// spark: a one-row braille line of a cumulative series over [t0, t1] in n cells (2 x 4 dots a cell), coloured by its
// current sign (green above 0, red below), a dim dotted zero line where 0 is in range, and a muted trend glyph over the
// last hour (▲ / ▼ / ▬). No data: a dim placeholder. ASCII: the trend glyph alone.
func (x *V2) spark(pts []mon2.Pt, t0, t1 int64, n int) string {
	m := x.m
	t := m.th
	if len(pts) == 0 || n <= 0 || t1 <= t0 {
		return t.Dim.Render(strings.Repeat(m.g("·", "."), max(0, n)) + "  ")
	}
	// the samples: the series' value at the end of each of 2n dot columns
	ns := 2 * n
	vals := make([]float64, ns)
	j, cur := 0, 0.0
	lo, hi := 0.0, 0.0
	for i := 0; i < ns; i++ {
		tt := t0 + (t1-t0)*int64(i+1)/int64(ns)
		for j < len(pts) && pts[j].T <= tt {
			cur = pts[j].V
			j++
		}
		vals[i] = cur
		lo, hi = math.Min(lo, cur), math.Max(hi, cur)
	}
	last := vals[ns-1]
	// the trend over the last hour (or the run when shorter)
	ago := t1 - 3600e9
	prev, k := 0.0, 0
	for k < len(pts) && pts[k].T <= ago {
		prev = pts[k].V
		k++
	}
	trend := m.g("▬", "=")
	switch d := last - prev; {
	case d > 0.0005:
		trend = m.g("▲", "^")
	case d < -0.0005:
		trend = m.g("▼", "v")
	}
	if m.ascii {
		return t.Dim.Render(padRight(core.FS(last, 3), n) + " " + trend)
	}
	line := t.Dim
	switch {
	case last > 0:
		line = t.Pos
	case last < 0:
		line = t.Neg
	}
	yOf := func(v float64) int { // 0 = the top dot row, 3 = the bottom
		if hi-lo < 1e-12 {
			return 3
		}
		return int(math.Round((hi - v) / (hi - lo) * 3))
	}
	zero := -1
	if lo < 0 && hi > 0 {
		zero = yOf(0)
	}
	bit := [2][4]rune{{0x01, 0x02, 0x04, 0x40}, {0x08, 0x10, 0x20, 0x80}}
	var b strings.Builder
	py := -1
	for c := 0; c < n; c++ {
		var bits rune
		for d := 0; d < 2; d++ {
			y := yOf(vals[2*c+d])
			if py >= 0 && py != y { // connect to the previous dot column
				for yy := min(py, y); yy <= max(py, y); yy++ {
					bits |= bit[d][yy]
				}
			}
			bits |= bit[d][y]
			py = y
		}
		if bits != 0 {
			b.WriteString(line.Render(string(0x2800 + bits)))
		} else if zero >= 0 {
			b.WriteString(t.Dim.Render(string(0x2800 + bit[0][zero])))
		} else {
			b.WriteString(" ")
		}
	}
	return b.String() + " " + t.Dim.Render(trend)
}

// ToggleSpark: the ARMS list's money lines on / off (s).
func (x *V2) ToggleSpark() { x.noSpark = !x.noSpark }

// ArmsListW: the ARMS list's width next to the arm's view (120+ columns): a name like MARKHOR POOLS needs a few cells more.
func (x *V2) ArmsListW(w int) int {
	lw := max(50, min(58, w*34/100))
	if x.b != nil && x.nameW() > 9 {
		lw = max(lw, 57)
	}
	return lw
}

// nameW: the widest arm name.
func (x *V2) nameW() int {
	n := 0
	for _, a := range x.b.ArmViews {
		n = max(n, ansi.StringWidth(a.Name))
	}
	return n
}

// shortNames: the names over 9 cells where the list has no room for them (a phone).
var shortNames = map[string]string{"MARKHOR POOLS": "MARK.POOL", "MARKHOR CURVE": "MARK.CURV"}

// Arms: the ARMS tab at w x bh, arm sel selected; listTop is the first list row shown (kept on screen with sel).
func (x *V2) Arms(w, bh, sel int, listTop *int) (string, int) {
	m := x.m
	t := m.th
	if x.b == nil || len(x.b.ArmViews) == 0 {
		return m.panel("ARMS", "", t.Lbl.Render("no arms in this run's records yet"), w, min(bh, 5)), 0
	}
	sel = max(0, min(sel, len(x.b.ArmViews)-1))
	a := x.b.ArmViews[sel]
	if w >= 120 {
		lw := x.ArmsListW(w)
		rw := w - lw - 1
		list, y0 := x.armList(lw, bh, sel, listTop)
		view := x.armView(a, rw, bh)
		return hcat(1, list, view), y0
	}
	lh := min(len(x.b.ArmViews)+3, max(6, bh/3))
	list, y0 := x.armList(w, lh, sel, listTop)
	return list + "\n" + x.armView(a, w, bh-lh), y0
}

// armList: the list panel (y0 = the first row's line inside the body).
func (x *V2) armList(w, h, sel int, listTop *int) (string, int) {
	m := x.m
	t := m.th
	inner := w - 4
	rows := max(1, h-3)
	if sel < *listTop {
		*listTop = sel
	}
	if sel >= *listTop+rows {
		*listTop = sel - rows + 1
	}
	*listTop = max(0, min(*listTop, max(0, len(x.b.ArmViews)-rows)))
	t0 := int64(x.b.NowNS - x.b.Up*1e9)
	t1 := int64(x.b.NowNS)
	np := x.NewPaper()
	tw := 0 // dip70: the new paper's cell is 3 wider (a gap, its trust glyph after the SOL; "unsupported" fills it)
	if np {
		tw = 3
	}
	// the name cell: the name and its type right after it ("T2 (P)"; armType in mon2); a narrow list keeps a 1-cell type column
	// ("T2      P") so the columns stay aligned. Names wider than 7 widen the cell up to 9 (longer ones are cut).
	nw := 7
	for _, a := range x.b.ArmViews {
		nw = max(nw, min(9, ansi.StringWidth(a.Name)))
	}
	if long := x.nameW(); long > nw && (inner-(3+long+4+18+tw)-4 >= 4 || (x.noSpark && inner >= 3+long+4+18+tw)) {
		nw = long // (MARKHOR POOLS: the whole name where the money line still fits)
	}
	full := inner-(3+nw+4+18+tw)-4 >= 4 || (x.noSpark && inner >= 3+nw+4+18+tw)
	cw := 3 + nw + 2 // the mark, the icon, a space, the name cell
	if full {
		cw = 3 + nw + 4
	}
	sw := max(4, min(14, inner-cw-18-tw-4)) // the money line: at most 14 cells (+ the trend glyph), never stretched
	hd := padRight("   arm", cw) + padLeft("live", 9) + padLeft("paper", 9+min(tw, 1)) + strings.Repeat(" ", max(0, tw-1)) + "  " + padRight("money", sw)
	if x.noSpark {
		sw, hd = 0, padRight("   arm", cw)+padLeft("live", 9)+padLeft("paper", 9+min(tw, 1))
	}
	nameCell := func(a mon2.ArmView) string {
		n := a.Name
		if s, ok := shortNames[n]; ok && ansi.StringWidth(n) > nw {
			n = s
		}
		if ansi.StringWidth(n) > nw {
			n = ansi.Truncate(n, nw, "…")
		}
		ty := a.Type
		if ty == "" {
			ty = "?"
		}
		if full {
			return t.Val.Render(n) + " " + x.typeStyle(ty).Render("("+ty+")") + strings.Repeat(" ", max(0, nw-ansi.StringWidth(n)))
		}
		return t.Val.Render(padRight(n, nw)) + " " + x.typeStyle(ty).Render(ty)
	}
	spark := func(pts []mon2.Pt) string {
		if sw == 0 {
			return ""
		}
		return x.spark(pts, t0, t1, sw)
	}
	ls := []string{t.Lbl.Render(cut(hd, inner))}
	for i := *listTop; i < len(x.b.ArmViews) && i < *listTop+rows; i++ {
		a := x.b.ArmViews[i]
		live, paper := t.Dim.Render(padLeft(m.g("—", "-"), 9)), t.Dim.Render(padLeft(m.g("—", "-"), 9))
		if a.HasLive {
			live = t.Money(a.Live, true, false).Render(padLeft(core.Sol(a.Live, true, 3, true), 9))
		}
		switch {
		case np:
			paper = x.p70Cell(a)
		case a.HasPaper:
			paper = lipgloss.NewStyle().Foreground(t.Violet).Render(padLeft(core.FS(a.Paper, 3), 9))
			if a.Paper < 0 {
				paper = t.Neg.Faint(true).Render(padLeft(core.FS(a.Paper, 3), 9))
			}
		}
		pts := a.LivePts
		if len(pts) == 0 {
			pts = x.paperPts(a)
		}
		mark := " "
		if i == sel {
			mark = m.g("▸", ">")
		}
		name := nameCell(a)
		l := x.modeIcon(a) + " " + name + live + paper + "  " + spark(pts)
		if i == sel {
			st := t.Sel.Background(t.SelBg).Bold(true)
			if t.Mono {
				st = st.Reverse(true)
			}
			plain := ansi.Strip(name + live + paper + "  ")
			l = st.Render(mark) + x.modeIcon(a) + st.Render(" "+plain) + spark(pts)
		} else {
			l = mark + l
		}
		ls = append(ls, cut(l, inner))
	}
	// the type legend: in the title next to the mode icons when it fits, else a line above TOTAL when there is room
	legend := x.typeLegend()
	modes := m.g("● live  ◐ log  ○ off  ▲ held", "* live  o log  . off  ! held")
	inTitle := ansi.StringWidth(" ARMS ")+ansi.StringWidth(" "+modes+"  "+legend+" ") <= w-4 && len(x.b.ArmViews) <= rows
	free := rows - (len(ls) - 1)
	// above TOTAL when there is room: the footnote of a live arm's paper (when one had log windows: its paper here is its live
	// period's, the whole run is on its card), then the type legend when it is not in the title (the footnote goes first when short)
	var foot []string
	if np {
		for _, a := range x.b.ArmViews {
			if a.P70 != nil && a.P70.Mixed {
				foot = append(foot, t.Dim.Render(cut("live arms: paper over their live period", inner)))
				break
			}
		}
	}
	if !inTitle {
		foot = append(foot, t.Dim.Render(cut(legend, inner)))
	}
	var pools *mon2.ArmView // MARKHOR POOLS: its money is real but not NET's: a TOTAL line of its own
	tail := 2
	for i := range x.b.ArmViews {
		if a := &x.b.ArmViews[i]; a.Key == "mk2p" && a.HasLive {
			pools = a
			if free >= 5 {
				tail = 3
			}
		}
	}
	for len(foot) > 0 && free < 2+tail+len(foot) {
		foot = foot[1:]
	}
	if len(foot) > 0 {
		for len(ls) < rows-tail-len(foot) {
			ls = append(ls, "")
		}
		ls = append(ls, foot...)
	}
	// the overview of live and paper under the rows, when there is room
	if free >= 4 {
		var ln, pn int
		var lv int64
		var pv float64
		for _, a := range x.b.ArmViews {
			if a.Key == "mk2p" && a.HasLive {
				continue
			}
			if a.Key == "reg" { // the regular buys: not pre-send (their live is in NET, not in NET's pre-send)
				if np || !a.HasPaper {
					continue
				}
				pn++
				pv += a.Paper
				continue
			}
			if a.HasLive && (a.Mode == "LIVE" || a.Mode == "PROBE" || a.LiveN > 0) {
				ln++
				lv += a.Live
			}
			switch {
			case np: // the new paper of the log arms (the live arms' is on their rows)
				if p := a.P70; p != nil && p.HasPaper && !p.Unsupported() && p.Mode != "live" {
					pn++
					pv += p.Paper
				}
			case a.HasPaper && !a.Shadow: // the log arms' paper (T2's / RA's shadow is on their rows)
				pn++
				pv += a.Paper
			}
		}
		for len(ls) < rows-tail {
			ls = append(ls, "")
		}
		ls = append(ls, m.subRule("TOTAL", inner))
		ls = append(ls, t.Good.Render(m.g("●", "*"))+t.Lbl.Render(fmt.Sprintf(" live  %2d arms ", ln))+t.Money(lv, true, true).Render(padLeft(core.Sol(lv, true, 3, true), 9))+
			t.Lbl.Render("  = NET's pre-send"))
		if tail == 3 {
			ls = append(ls, t.Good.Render(m.g("●", "*"))+t.Lbl.Render(" live   pools  ")+t.Money(pools.Live, true, true).Render(padLeft(core.Sol(pools.Live, true, 3, true), 9))+
				t.Lbl.Render("  not in NET; with it ")+t.Money(x.b.WithPools, true, false).Render(core.Sol(x.b.WithPools, true, 3, true)))
		}
		pst := lipgloss.NewStyle().Foreground(t.Violet).Bold(true)
		ls = append(ls, t.Warn.Render(m.g("◐", "o"))+t.Lbl.Render(fmt.Sprintf(" paper %2d arms ", pn))+pst.Render(padLeft(core.FS(pv, 3), 9))+t.Lbl.Render("  never in NET"))
	}
	right := ""
	switch {
	case len(x.b.ArmViews) > rows:
		right = t.Acc.Render(fmt.Sprintf("%d/%d", sel+1, len(x.b.ArmViews)))
	case inTitle:
		right = t.Lbl.Render(modes) + t.Dim.Render("  "+legend)
	default:
		right = t.Lbl.Render(modes)
	}
	return m.panel("ARMS", right, strings.Join(ls, "\n"), w, h), 2
}

// armView: the selected arm's view.
func (x *V2) armView(a mon2.ArmView, w, h int) string {
	m := x.m
	t := m.th
	var out []string
	used := 0
	add := func(s string) {
		out = append(out, s)
		used += lines(s)
	}
	// the title panel: what it does, the mode, since when, the setup
	badge := x.modeIcon(a) + " " + t.B.Render(a.Mode)
	if a.Held {
		badge += t.Warn.Render("  " + a.Status)
	}
	desc := t.Val.Render(a.Line)
	if a.Line == "" {
		desc = t.Lbl.Render(a.Desc)
	}
	sub := t.Lbl.Render("since ") + t.Val.Render(core.T12Date(float64(a.Since), false))
	if a.Setup != "" {
		sub += t.Dim.Render("  "+m.g("·", "|")+"  ") + t.Val.Render(a.Setup)
	}
	if a.Status != "" && !a.Held {
		sub += t.Dim.Render("  "+m.g("·", "|")+"  ") + t.Lbl.Render(a.Status)
	}
	title := a.Name
	if a.Desc != "" {
		title += " " + m.g("·", "|") + " " + a.Desc
	}
	title += " " + m.g("·", "|") + " " + mon2.ArmTypeWord(a.Type) // pre-send / reactive / filter / type ?
	head := []string{cut(desc, w-4)}
	empty := []string{a.Empty}
	if mon2.StateArm(a.Key) { // BOTH, SELLER ...: the whole line, on a phone too
		if head = nil; a.Line != "" {
			for _, l := range core.WrapText(a.Line, max(10, w-4), 0) {
				head = append(head, t.Val.Render(l))
			}
		} else {
			head = []string{cut(desc, w-4)}
		}
		empty = core.WrapText(a.Empty, max(10, w-4), 0)
	}
	add(m.panel(title, badge, strings.Join(head, "\n")+"\n"+cut(sub, w-4), w, len(head)+3))
	if a.Empty != "" {
		for i := range empty {
			empty[i] = t.Lbl.Render(empty[i])
		}
		add(m.panel("", "", strings.Join(empty, "\n"), w, len(empty)+2))
		return strings.Join(out, "\n")
	}
	// the cards: the headline in big digits, LIVE, PAPER (dip70: the new paper unless p shows the old one)
	np := x.NewPaper()
	headline, hl, isLive, hasHead := 0.0, "", false, true
	switch {
	case a.HasLive:
		headline, hl, isLive = float64(a.Live)/core.LAM, "LIVE "+m.g("◎", "SOL"), true
	case np && a.P70 != nil && a.P70.HasPaper && !a.P70.Unsupported():
		headline, hl = a.P70.Paper, "PAPER "+m.g("◎", "SOL")
	case np: // no number to show big (unsupported, or no new paper): the cards take the width
		hasHead = false
	case a.HasPaper:
		headline, hl = a.Paper, "PAPER "+m.g("◎", "SOL")
	}
	x.short = a.Sch != nil && h < 30 // SCH on a short screen: compact cards, its limits / stage lines first
	pcard := x.paperCard
	if np {
		pcard = x.paper70Card
	}
	liveC := x.liveCard(a, 34)
	paperC := pcard(a, 34)
	ch := max(len(liveC), len(paperC))
	rows := 3
	if h < 30 || ch < 5 {
		rows = 2
	}
	big := bigText(core.FS(headline, 3), rows, m.ascii)
	st := t.Money(int64(headline*core.LAM), true, true)
	if !isLive && !t.Mono {
		st = lipgloss.NewStyle().Foreground(t.Violet).Bold(true)
		if headline < 0 {
			st = t.Neg
		}
	}
	var bl []string
	for _, r := range big {
		bl = append(bl, st.Render(r))
	}
	bw := 0
	for _, r := range big {
		bw = max(bw, ansi.StringWidth(r))
	}
	ch = max(ch, len(bl)+1)
	bl = append(bl, t.Lbl.Render(hl))
	cardH := ch + 2
	paperT := "PAPER"
	switch {
	case a.Seller != nil || a.Own != nil:
		paperT = "PAPER " + m.g("·", "|") + " its own"
		if p := a.P70; p != nil && p.Mixed {
			paperT = "PAPER " + m.g("·", "|") + " live period"
		}
	case np:
		paperT = "PAPER " + m.g("·", "|") + " new"
		if p := a.P70; p != nil && p.Model != "" {
			paperT = "PAPER " + m.g("·", "|") + " model " + p.Model
		}
		if p := a.P70; p != nil && p.Mixed { // a live arm that had log windows: its paper here is its live period's
			paperT = "PAPER " + m.g("·", "|") + " live period"
		}
	case a.Shadow:
		paperT = "PAPER " + m.g("·", "|") + " its shadow"
	}
	ptitle := func(pw int) string { // a live period's card: + the model when it is wide enough
		if p := a.P70; np && p != nil && p.Mixed && p.Model != "" && ansi.StringWidth(paperT)+ansi.StringWidth(" · model "+p.Model)+6 <= pw {
			return paperT + " " + m.g("·", "|") + " model " + p.Model
		}
		return paperT
	}
	if w >= 90 && hasHead {
		hw := bw + 4
		cw := (w - hw - 2) / 2
		if a.Shadow && !np { // the shadow's card has the longer lines: LIVE keeps what its lines need
			cw = min(cw, max(34, (w-hw-2)*45/100))
		}
		pw := w - hw - cw - 2
		liveC, paperC = x.liveCard(a, cw-4), pcard(a, pw-4)
		cardH = max(cardH, len(liveC)+2, len(paperC)+2)
		add(hcat(1, m.panel("", "", strings.Join(bl, "\n"), hw, cardH), m.panel("LIVE", "", strings.Join(liveC, "\n"), cw, cardH),
			m.panel(ptitle(pw), "", strings.Join(paperC, "\n"), pw, cardH)))
	} else {
		cw := (w - 1) / 2
		liveC, paperC = x.liveCard(a, cw-4), pcard(a, w-cw-1-4)
		add(hcat(1, m.panel("LIVE", "", strings.Join(liveC, "\n"), cw, max(len(liveC), len(paperC))+2),
			m.panel(ptitle(w-cw-1), "", strings.Join(paperC, "\n"), w-cw-1, max(len(liveC), len(paperC))+2)))
	}
	if np && a.P70 != nil && a.P70.Mode == "live" && !a.P70.Unsupported() && !a.P70.Own { // the owner's bar and the drift alarm, cut to what fits
		barL, right := x.p70BarLines(a.P70, w-4)
		if room := h - used; room >= 3 {
			if len(barL) > room-2 {
				barL = barL[:room-2]
			}
			add(m.panel("PAPER "+m.g("·", "|")+" OWNER'S BAR", right, strings.Join(barL, "\n"), w, len(barL)+2))
		}
	}
	// the budgets and the stage line (an alert note first: SCH's budget / stop / hold)
	var bud []string
	for _, n := range a.Notes {
		if n.Warn {
			bud = append(bud, cut(t.Warn.Render(m.g("▲", "!")+" "+n.Text), w-4))
		}
	}
	for _, b := range a.Budgets {
		frac := 0.0
		if b.Cap > 0 {
			frac = b.Used / b.Cap
		}
		f := func(v float64) string {
			if b.Unit == "" {
				return fmt.Sprintf("%.0f", v)
			}
			return core.F(v, 3)
		}
		label := padRight(b.Name, 24)
		txt := t.Val.Render(f(b.Used)) + t.Lbl.Render(" / "+f(b.Cap)+" "+b.Unit)
		bw := max(6, min(30, w-4-ansi.StringWidth(label)-ansi.StringWidth(txt)-4))
		bud = append(bud, t.Lbl.Render(label)+m.usageBar(frac, bw)+"  "+txt)
	}
	stages := a.Stages
	if a.Stage != nil {
		stages = append([]mon2.Stage{*a.Stage}, stages...)
	}
	for _, s := range stages {
		icon := t.Bad.Render(m.g("✗", "x"))
		switch {
		case s.Pass && s.Wait:
			icon = t.Dim.Render(m.g("◌", "~")) // not judged yet
		case s.Pass:
			icon = t.Good.Render(m.g("✓", "+"))
		case s.Wait:
			icon = t.Warn.Render(m.g("◌", "~"))
		}
		frac := 0.0
		if s.Target > 0 {
			frac = math.Max(0, math.Min(1, s.Value/s.Target))
		}
		l := icon + " " + t.Val.Render(s.Text)
		if !s.NoBar {
			l += "  " + m.bar(frac, max(6, min(24, w-ansi.StringWidth(s.Text)-12)), t.Pink, t.Violet, t.Indigo)
		}
		bud = append(bud, l)
	}
	for _, n := range a.Notes {
		if !n.Warn {
			bud = append(bud, cut(t.Lbl.Render(n.Text), w-4))
		}
	}
	// the recent fills / paper records
	var rec []string
	recent := a.Recent
	if np && (len(recent) == 0 || !recent[0].Live) { // the old paper's records hidden: the new paper's windows
		recent = nil
		if a.P70 != nil {
			recent = a.P70.Recent
		}
	}
	anyPaper := false
	for _, r := range recent {
		anyPaper = anyPaper || (np && r.Live && r.HasPaper)
	}
	for _, r := range recent {
		sol := t.Money(int64(r.Sol*core.LAM), true, false).Render(padLeft(core.FS(r.Sol, 4), 9))
		if !r.Live {
			sol = lipgloss.NewStyle().Foreground(t.Violet).Render(padLeft(core.FS(r.Sol, 4), 9))
		}
		pc := padLeft("", 6)
		if r.Has {
			pc = t.Money(int64(r.Sol*core.LAM), true, false).Render(padLeft(fmt.Sprintf("%+.0f%%", r.Pct), 6))
		}
		why := t.Lbl.Render(r.Why)
		if strings.HasPrefix(r.Why, "▲") || strings.Contains(r.Why, "burst") {
			why = t.Warn.Render(r.Why)
		}
		if anyPaper { // dip70: the window's paper next to the fill
			pp := t.Dim.Render(padRight("", 10))
			if r.HasPaper {
				pp = lipgloss.NewStyle().Foreground(t.Violet).Render(padRight("p "+core.FS(r.Paper, 4), 10))
			}
			why = pp + why
		}
		rec = append(rec, cut(t.Lbl.Render(padLeft(core.T12(float64(r.T), false), 8))+"  "+t.Val.Render(padRight(core.Short(r.Mint, 8), 9))+sol+pc+"  "+why, w-4))
	}
	recTitle := "RECENT FILLS"
	if len(recent) > 0 && !recent[0].Live {
		recTitle = "RECENT PAPER"
	}
	budH := 0
	if len(bud) > 0 {
		budH = len(bud) + 2
	}
	recH := 0
	if len(rec) > 0 {
		recH = min(len(rec), 8) + 2
	}
	chartH := h - used - budH - recH
	if chartH < 7 && recH > 4 && chartH+recH-4 >= 7 { // a short screen: fewer recent rows, when that makes room for the chart
		cut := 7 - chartH
		recH -= cut
		chartH += cut
	}
	if chartH >= 7 { // at least 3 rows of dots, else no chart
		chartH = min(chartH, 18)
		add(x.armChart(a, w, chartH))
	}
	if room := h - used; budH > room && len(a.Stages) > 0 && room >= 3 { // SCH: its lines before the recent rows, cut to what fits
		bud, budH = bud[:room-2], room
	}
	if budH > 0 && h-used >= budH {
		bt := "LIMITS"
		switch {
		case len(stages) > 0 && len(a.Budgets) == 0:
			bt = "STAGE"
		case len(stages) > 0:
			bt = "LIMITS · STAGE"
		case len(a.Budgets) == 0 && a.Sch == nil:
			bt = "NOTES"
		}
		add(m.panel(bt, "", strings.Join(bud, "\n"), w, budH))
	}
	if recH > 0 && h-used >= 3 {
		rh := min(recH, h-used)
		hint := ""
		if recent[0].Live {
			hint = t.Lbl.Render("enter: its trades")
		}
		add(m.panel(recTitle, hint, strings.Join(rec, "\n"), w, rh))
	}
	return strings.Join(out, "\n")
}

func (x *V2) liveCard(a mon2.ArmView, iw int) []string {
	m := x.m
	t := m.th
	if !a.HasLive && a.LiveN == 0 {
		if s := a.Sch; s != nil && s.Mode == "live" {
			return []string{t.Lbl.Render("LIVE: no window armed yet"), t.Dim.Render(cut(core.IC(s.WouldArms)+" would-arms so far", max(10, iw)))}
		}
		return []string{t.Lbl.Render("not live in this run")}
	}
	var out []string
	out = append(out, m.kv("fills", 8, t.Val.Render(fmt.Sprint(a.LiveN))+t.Lbl.Render("  ")+t.Pos.Render(fmt.Sprintf("%d W", a.LiveW))+t.Lbl.Render(" · ")+
		t.Neg.Render(fmt.Sprintf("%d L", a.LiveL))))
	if a.LiveN > 0 {
		out = append(out, m.kv("win", 8, t.Val.Render(fmt.Sprintf("%.0f%%", float64(a.LiveW)/float64(a.LiveN)*100))))
	}
	out = append(out, m.kv("net", 8, t.Money(a.Live, true, true).Render(core.Sol(a.Live, true, 4, true)+" "+m.g("◎", "SOL"))+t.Lbl.Render("  ")+
		t.Money(int64(a.PerH*core.LAM), true, false).Render(core.FS(a.PerH, 3)+"/h")))
	if a.LiveW+a.LiveL > 0 && !x.short {
		out = append(out, m.kv("avg", 8, t.Pos.Render(core.FS(a.AvgWin, 3))+t.Lbl.Render(" / ")+t.Neg.Render(core.FS(a.AvgLoss, 3))))
	}
	if s := a.Sch; s != nil { // dip69 SCH: the parts of its NET, its windows
		out = append(out, m.kv("real", 8, t.Money(s.Real, true, false).Render(core.Sol(s.Real, true, 4, true)+" "+m.g("◎", "SOL"))+
			t.Lbl.Render(" rent ")+t.Money(s.Rent, true, false).Render(core.Sol(s.Rent, true, 4, true))))
		out = append(out, m.kv("failed", 8, t.Money(-s.Fees, true, false).Render(core.Sol(-s.Fees, true, 4, true)+" "+m.g("◎", "SOL"))+
			t.Lbl.Render(" · "+core.IC(s.FeeN)+" tries")))
		out = append(out, m.kv("armed", 8, t.Val.Render(core.IC(s.WouldLive))+t.Lbl.Render(" of "+core.IC(s.WouldArms)+" would-arms")))
		if s.NotArmed != "" && !x.short {
			out = append(out, t.Dim.Render(cut("not armed: "+s.NotArmed, max(10, iw))))
		}
		if x.short {
			return out
		}
	}
	for _, d := range a.LiveMore {
		out = append(out, m.kv(d.Label, 8, t.Val.Render(cut(d.Text, max(4, iw-8)))))
	}
	foot := "realized + rent - failed tries"
	if a.LiveFoot != "" {
		foot = a.LiveFoot
	}
	for _, l := range core.WrapText(foot, max(10, iw), 0) {
		out = append(out, t.Dim.Render(l))
	}
	return out
}

// sellerCard: SELLER's PAPER card (dip100: its own records, the same card in the new and the old paper).
func (x *V2) sellerCard(a mon2.ArmView, iw int) []string {
	m := x.m
	t := m.th
	s := a.Seller
	if !s.Has {
		return []string{t.Lbl.Render("no numbers yet"), t.Dim.Render(cut("the first: after a minute", max(10, iw)))}
	}
	money := func(v float64) string {
		st := lipgloss.NewStyle().Foreground(t.Violet).Bold(true)
		if v < 0 {
			st = t.Neg
		}
		return st.Render(core.FS(v, 4) + " " + m.g("◎", "SOL"))
	}
	const lw = 9
	win := ""
	if s.Fills > 0 {
		win = t.Lbl.Render(fmt.Sprintf(" · won %d", s.Wins))
	}
	out := []string{
		m.kv("paper", lw, money(s.Net)),
		m.kv("cautious", lw, money(s.Cautious)),
		m.kv("buys", lw, t.Val.Render(core.IC(s.Fills))+win),
		m.kv("early", lw, t.Val.Render(core.IC(s.Early))),
		m.kv("armed", lw, t.Val.Render(core.IC(int64(s.Coins)))+t.Lbl.Render(" coins")),
		m.kv("", lw, t.Val.Render(core.IC(s.Slots))+t.Lbl.Render(" slots")),
	}
	for i, l := range core.WrapText("never in NET; early = he sold a slot sooner than the models said", max(10, iw), 0) {
		if i < 3 {
			out = append(out, t.Dim.Render(l))
		}
	}
	return out
}

// ownCard: the PAPER card of an arm with its own notes (MARKHOR POOLS / CURVE, SELLER2, SWEEP).
func (x *V2) ownCard(a mon2.ArmView, iw int) []string {
	m := x.m
	t := m.th
	c := a.Own
	money := func(v float64) string {
		st := lipgloss.NewStyle().Foreground(t.Violet).Bold(true)
		if v < 0 {
			st = t.Neg
		}
		return st.Render(core.FS(v, 4) + " " + m.g("◎", "SOL"))
	}
	const lw = 9
	out := []string{m.kv("normal", lw, money(c.Net))}
	if c.HasC {
		out = append(out, m.kv("cautious", lw, money(c.Cautious)))
	}
	for _, d := range c.Lines {
		out = append(out, m.kv(d.Label, lw, t.Val.Render(cut(d.Text, max(4, iw-lw)))))
	}
	for i, l := range core.WrapText(c.Foot, max(10, iw), 0) {
		if i < 4 {
			out = append(out, t.Dim.Render(l))
		}
	}
	return out
}

func (x *V2) paperCard(a mon2.ArmView, iw int) []string {
	if a.Own != nil {
		return x.ownCard(a, iw)
	}
	if a.Seller != nil {
		return x.sellerCard(a, iw)
	}
	m := x.m
	t := m.th
	wrap := func(s string, n int) []string {
		var out []string
		for i, l := range core.WrapText(s, max(10, iw), 0) {
			if i >= n {
				break
			}
			out = append(out, t.Dim.Render(l))
		}
		return out
	}
	if !a.HasPaper && a.PaperN == 0 {
		if a.PaperNote != "" {
			return wrap(a.PaperNote, 4)
		}
		return []string{t.Lbl.Render("no paper for this arm")}
	}
	violet := lipgloss.NewStyle().Foreground(t.Violet)
	pmoney := func(v float64, d int) string {
		st := violet.Bold(true)
		if v < 0 {
			st = t.Neg
		}
		return st.Render(core.FS(v, d) + " " + m.g("◎", "SOL"))
	}
	var out []string
	wr := t.Dim.Render(m.g("—", "-"))
	if a.PFills > 0 {
		wr = t.Val.Render(fmt.Sprintf("%.0f%%", float64(a.PWins)/float64(a.PFills)*100))
	}
	if s := a.Sch; s != nil { // dip69 SCH: its would-windows' paper at its size and at T2's
		const lw = 11
		perFill := func(net float64, n int64) string {
			if n == 0 {
				return m.g("—", "-")
			}
			return fmt.Sprintf("%+.1f", net/float64(n)*1e3)
		}
		out = append(out, m.kv("would-arms", lw, t.Val.Render(core.IC(s.WouldArms))+t.Lbl.Render(" · ended "+core.IC(s.Ended))))
		out = append(out, m.kv("would-fill", lw, t.Val.Render(core.IC(s.WouldFills))+t.Lbl.Render(" · win ")+wr))
		out = append(out, m.kv("paper", lw, pmoney(s.Paper, 4)+t.Lbl.Render(" at "+core.F(s.Size, 2))))
		if s.SizeT2 > 0 {
			out = append(out, m.kv("T2 size", lw, pmoney(s.PaperT2, 4)+t.Lbl.Render(" at "+core.F(s.SizeT2, 2))))
		}
		out = append(out, m.kv("per fill", lw, violet.Render(perFill(s.Paper, s.PaperN))+t.Lbl.Render(" · ")+violet.Render(perFill(s.PaperT2, s.PaperNT2))+t.Lbl.Render(" mSOL")))
		if x.short {
			return out
		}
		out = append(out, m.kv("per hour", lw, violet.Render(core.FS(a.PPerH, 3)+"/h")))
		return append(out, wrap(a.PaperWhy, 2)...)
	}
	if a.Shadow { // T2 / RA: the engine's shadow on every trigger, split by what live did with it
		const lw = 12
		wn := " of " + core.IC(a.PaperN) + " windows"
		if lw+len(core.IC(a.PFills))+len(wn) > iw {
			wn = " of " + core.IC(a.PaperN)
		}
		out = append(out, m.kv("would fill", lw, t.Val.Render(core.IC(a.PFills))+t.Lbl.Render(wn)))
		out = append(out, m.kv("win", lw, wr))
		out = append(out, m.kv("all windows", lw, pmoney(a.Paper, 4)+t.Lbl.Render(" ")+violet.Render(core.FS(a.PPerH, 3)+"/h")))
		out = append(out, m.kv("armed live", lw, t.Val.Render(core.IC(a.PArmedN))+t.Lbl.Render(" fills ")+pmoney(a.PArmed, 4)))
		pct := ""
		if a.PFills > 0 {
			pct = fmt.Sprintf(" (%.0f%%)", float64(a.PMatch)/float64(a.PFills)*100)
		}
		out = append(out, m.kv("live filled", lw, t.Val.Render(core.IC(a.PMatch))+t.Lbl.Render(" of "+core.IC(a.PFills)+pct)))
		var r string
		switch {
		case a.HasRatio:
			f := "%.0f%%"
			if math.Abs(a.Ratio) < 0.095 {
				f = "%.1f%%"
			}
			r = t.Money(int64(a.Ratio*core.LAM), true, false).Render(fmt.Sprintf(f, a.Ratio*100))
			if a.PaperSize > 0 && a.LiveSize > 0 && math.Abs(a.LiveSize/a.PaperSize-1) > 0.005 {
				r += t.Dim.Render(fmt.Sprintf("  size x%.2f", a.LiveSize/a.PaperSize))
			}
		case !a.HasLive:
			r = t.Dim.Render(m.g("—", "-") + " not live")
		default:
			r = t.Dim.Render(m.g("—", "-") + " armed paper <= 0")
		}
		out = append(out, m.kv("live÷paper", lw, r))
		return append(out, wrap(a.PaperWhy, 2)...)
	}
	would := a.Would
	if !a.HasWould {
		would = a.PFills
	}
	out = append(out, m.kv("would", 8, t.Val.Render(core.IC(would))+t.Lbl.Render(" fills")))
	out = append(out, m.kv("win", 8, wr))
	out = append(out, m.kv("paper", 8, pmoney(a.Paper, 4)+t.Lbl.Render("  ")+violet.Render(core.FS(a.PPerH, 3)+"/h")))
	if a.PaperN > 0 {
		lbl := "windows"
		if a.Key == "reg" {
			lbl = "picks"
		}
		out = append(out, m.kv(lbl, 8, t.Val.Render(core.IC(a.PaperN))))
	}
	if a.PaperWhy != "" {
		out = append(out, t.Dim.Render(a.PaperWhy))
	}
	return out
}

// armChart: the cumulative P&L over the run, live solid and paper dotted (violet), in braille.
func (x *V2) armChart(a mon2.ArmView, w, h int) string {
	m := x.m
	t := m.th
	t0 := int64(x.b.NowNS - x.b.Up*1e9)
	t1 := int64(x.b.NowNS)
	violet := lipgloss.NewStyle().Foreground(t.Violet)
	legend := ""
	if len(a.LivePts) > 0 {
		legend += t.Good.Render(m.g("━", "=")+" live") + "  "
	}
	ppts := x.paperPts(a)
	switch {
	case x.NewPaper():
		if len(ppts) > 0 {
			if a.P70.Own {
				legend += violet.Render(m.g("┅", ":") + " paper (its own records)")
			} else if a.P70.Mixed {
				legend += violet.Render(m.g("┅", ":") + " paper, live period (model " + a.P70.Model + ")")
			} else {
				legend += violet.Render(m.g("┅", ":") + " paper (model " + a.P70.Model + ")")
			}
		}
	case len(a.PaperPts) > 0:
		if a.Shadow {
			legend += violet.Render(m.g("┅", ":") + " paper (row c, all windows)")
		} else {
			legend += violet.Render(m.g("┅", ":") + " paper (its records)")
		}
	}
	inner := w - 4
	ph := h - 2
	if len(a.LivePts) == 0 && len(ppts) == 0 || t1 <= t0 {
		msg := "no closed fills or paper records yet"
		if x.NewPaper() && a.P70 != nil && a.P70.Unsupported() {
			msg = "no closed fills; the new paper has no number for this arm (unsupported)"
		}
		return m.panel("P&L over the run ("+m.g("◎", "SOL")+")", legend, t.Lbl.Render(cut(msg, w-4)), w, min(h, 3))
	}
	body := brailleChart(t, m.ascii, inner, ph, t0, t1, [][]mon2.Pt{a.LivePts, ppts}, []lipgloss.Style{t.Good, violet}, []bool{false, true})
	return m.panel("P&L over the run ("+m.g("◎", "SOL")+")", legend, body, w, h)
}

// brailleChart: step lines of cumulative series in a w x h cell area: y labels on the left ("┤" / "┼" at zero), the
// time axis and its labels at the bottom. dotted series draw every other dot column.
func brailleChart(t *Theme, ascii bool, w, h int, t0, t1 int64, series [][]mon2.Pt, styles []lipgloss.Style, dotted []bool) string {
	ph := max(1, h-2)
	lo, hi := 0.0, 0.0
	for _, s := range series {
		for _, p := range s {
			lo, hi = math.Min(lo, p.V), math.Max(hi, p.V)
		}
	}
	if hi-lo < 1e-9 {
		hi, lo = hi+0.01, lo-0.01
	}
	labs := []string{core.FS(hi, 3), "0", core.FS(lo, 3)}
	lw := 0
	for _, l := range labs {
		lw = max(lw, len(l))
	}
	pw := max(4, w-lw-1)
	dw, dh := pw*2, ph*4
	yOf := func(v float64) int { return int(math.Round((hi - v) / (hi - lo) * float64(dh-1))) }
	type cell struct {
		bits uint8
		si   int
	}
	grid := make([][]cell, ph)
	for i := range grid {
		grid[i] = make([]cell, pw)
		for j := range grid[i] {
			grid[i][j].si = -1
		}
	}
	dotBit := [2][4]uint8{{0x01, 0x02, 0x04, 0x40}, {0x08, 0x10, 0x20, 0x80}}
	set := func(dx, dy, si int) {
		if dx < 0 || dx >= dw || dy < 0 || dy >= dh {
			return
		}
		c := &grid[dy/4][dx/2]
		c.bits |= dotBit[dx%2][dy%4]
		if c.si < 0 || si < c.si {
			c.si = si
		}
	}
	for si := len(series) - 1; si >= 0; si-- { // the first series (live) drawn last: it wins a shared cell
		s := series[si]
		if len(s) == 0 {
			continue
		}
		j, cur, prev := 0, 0.0, -1
		for dx := 0; dx < dw; dx++ {
			tt := t0 + (t1-t0)*int64(dx+1)/int64(dw)
			for j < len(s) && s[j].T <= tt {
				cur = s[j].V
				j++
			}
			y := yOf(cur)
			if dotted[si] && (dx/2)%2 == 1 { // dashed: every other cell (a busy series stays a line, not scattered dots)
				prev = y
				continue
			}
			if prev >= 0 && prev != y { // the step's vertical part
				for yy := min(prev, y); yy <= max(prev, y); yy++ {
					set(dx, yy, si)
				}
			}
			set(dx, y, si)
			prev = y
		}
	}
	zeroRow := yOf(0) / 4
	var ls []string
	for r := 0; r < ph; r++ {
		lab, axis := "", "│"
		switch {
		case r == 0:
			lab, axis = labs[0], "┤"
		case r == zeroRow:
			lab, axis = labs[1], "┼"
		case r == ph-1:
			lab, axis = labs[2], "┤"
		}
		if ascii {
			axis = map[string]string{"│": "|", "┤": "+", "┼": "+"}[axis]
		}
		var b strings.Builder
		b.WriteString(t.Lbl.Render(padLeft(lab, lw)) + t.Rule.Render(axis))
		for c := 0; c < pw; c++ {
			cl := grid[r][c]
			switch {
			case cl.bits != 0 && !ascii:
				b.WriteString(styles[cl.si].Render(string(rune(0x2800 + int(cl.bits)))))
			case cl.bits != 0:
				b.WriteString(styles[cl.si].Render("*"))
			case r == zeroRow:
				if ascii {
					b.WriteString(t.Dim.Render("-"))
				} else {
					b.WriteString(t.Dim.Render("┈"))
				}
			default:
				b.WriteString(" ")
			}
		}
		ls = append(ls, b.String())
	}
	hr, corner := "─", "└"
	if ascii {
		hr, corner = "-", "+"
	}
	ls = append(ls, strings.Repeat(" ", lw)+t.Rule.Render(corner+strings.Repeat(hr, pw)))
	left, mid, right := core.T12(float64(t0), false), core.T12(float64(t0+(t1-t0)/2), false), core.T12(float64(t1), false)
	axis := []rune(strings.Repeat(" ", pw+1))
	put := func(at int, s string) {
		for i, r := range []rune(s) {
			if at+i >= 0 && at+i < len(axis) {
				axis[at+i] = r
			}
		}
	}
	put(1, left)
	put((pw+1)/2-len(mid)/2, mid)
	put(pw+1-len(right), right)
	ls = append(ls, strings.Repeat(" ", lw)+t.Lbl.Render(string(axis)))
	return strings.Join(ls, "\n")
}

// ------------------------------------------------------------------------------------------------ dip70: the new paper

// HasPaper70: the run has dip70's paper records (the p key has something to switch).
func (x *V2) HasPaper70() bool { return x.b != nil && x.b.P70 != nil }

// NewPaper: ARMS shows dip70's new paper (the default when the run has it; p shows the old paper during the transition).
func (x *V2) NewPaper() bool { return x.HasPaper70() && !x.oldPaper }

// OldPaper: p was pressed (whatever the run has).
func (x *V2) OldPaper() bool { return x.oldPaper }

// TogglePaper: p, the new paper <-> the old one (shadow row c, the RA observatory paper, the arms' own paper records); a note.
func (x *V2) TogglePaper() string {
	if !x.HasPaper70() {
		return "no new paper in this run: the old paper is all there is"
	}
	x.oldPaper = !x.oldPaper
	if x.oldPaper {
		return "OLD paper (shadow row c, RA obs, the arms' records): p for the new"
	}
	return "new paper (model " + x.b.P70.Model + "): p for the old"
}

// paperCell: the tab bar's cell of the model in use (its version, sha, dropped records), in at most avail cells.
func (x *V2) paperCell(avail int) string {
	if !x.HasPaper70() || avail < 8 {
		return ""
	}
	m := x.m
	t := m.th
	p := x.b.P70
	mod := p.Model
	if mod == "" {
		mod = "?"
	}
	short := "paper " + mod
	long := short
	if p.Sha != "" {
		long += " " + p.Sha
	}
	drop := ""
	if p.Dropped > 0 {
		drop = fmt.Sprintf(" %s dropped %d", m.g("·", "|"), p.Dropped)
	}
	st := lipgloss.NewStyle().Foreground(t.Violet)
	if x.oldPaper {
		st = t.Dim
	}
	for _, c := range [][2]string{{long, drop}, {short, drop}, {"", strings.TrimPrefix(drop, " "+m.g("·", "|")+" ")}, {short, ""}} {
		if c[0] == "" && c[1] == "" {
			continue
		}
		if ansi.StringWidth(c[0]+c[1]) <= avail {
			return st.Render(c[0]) + t.Warn.Render(c[1])
		}
	}
	return ""
}

// p70Trust: the arm's trust as shown (a live arm whose drift alarm is on is "drift" whatever the status said).
func p70Trust(p *mon2.P70View) string {
	if p.Unsupported() {
		return "unsupported"
	}
	if p.Mode == "live" && p.DriftOn {
		return "drift"
	}
	return p.Trust
}

func (x *V2) trustGlyph(p *mon2.P70View) string {
	m := x.m
	t := m.th
	switch p70Trust(p) {
	case "ok":
		return t.Good.Render(m.g("✓", "+"))
	case "drift":
		return t.Bad.Render(m.g("✗", "x"))
	case "rough":
		return t.Dim.Render("~")
	case "borrowed":
		return t.Dim.Render(m.g("≈", "="))
	case "out":
		return t.Bad.Render("!")
	case "wait", "dry":
		return t.Dim.Render(m.g("·", "."))
	case "unverified": // PF2's paper reader (dip70a): not checked on a journal yet
		return t.Dim.Render("?")
	}
	return " "
}

// p70Cell: the list's new-paper cell (10 cells of SOL, a space, its trust glyph; "unsupported" in all 12, never a number).
func (x *V2) p70Cell(a mon2.ArmView) string {
	m := x.m
	t := m.th
	p := a.P70
	switch {
	case p == nil:
		return t.Dim.Render(padLeft(m.g("—", "-"), 10)) + "  "
	case p.Unsupported():
		return t.Dim.Render(padLeft("unsupported", 12))
	case !p.HasPaper:
		return t.Dim.Render(padLeft(m.g("—", "-"), 10)) + " " + x.trustGlyph(p)
	}
	st := lipgloss.NewStyle().Foreground(t.Violet)
	if p.Paper < 0 {
		st = t.Neg.Faint(true)
	}
	return st.Render(padLeft(core.FS(p.Paper, 3), 10)) + " " + x.trustGlyph(p)
}

// paperPts: the paper series shown (the new paper's statuses, or the old paper's records).
func (x *V2) paperPts(a mon2.ArmView) []mon2.Pt {
	if x.NewPaper() {
		if a.P70 == nil || a.P70.Unsupported() {
			return nil
		}
		return a.P70.Pts
	}
	return a.PaperPts
}

var p70Notes = map[string]string{
	"ok":         "live inside the owner's bar",
	"drift":      "live outside the owner's bar",
	"rough":      "log arm, its own landing: rough",
	"borrowed":   "no own landing: pooled library",
	"out":        "live outside the owner's bar (no drift alarm yet)",
	"wait":       "live, too few windows to judge yet",
	"dry":        "a dry run's / a replay's windows: no live outcome",
	"unverified": "PF2's paper reader: built from the code, not yet checked on a journal",
}

// paper70Card: the PAPER card in the new paper (the engine's paper_status entry of the arm: the common shape).
func (x *V2) paper70Card(a mon2.ArmView, iw int) []string {
	if a.Own != nil {
		return x.ownCard(a, iw)
	}
	if a.Seller != nil {
		return x.sellerCard(a, iw)
	}
	m := x.m
	t := m.th
	wrap := func(s string, n int, st lipgloss.Style) []string {
		var out []string
		for i, l := range core.WrapText(s, max(10, iw), 0) {
			if i >= n {
				break
			}
			out = append(out, st.Render(l))
		}
		return out
	}
	p := a.P70
	if p == nil {
		out := append([]string{t.Lbl.Render("no new paper for this arm")}, wrap("the engine's paper status does not list it", 2, t.Dim)...)
		if a.HasPaper { // its own records' paper (the old paper: p)
			st := lipgloss.NewStyle().Foreground(t.Violet)
			if a.Paper < 0 {
				st = t.Neg
			}
			out = append(out, t.Lbl.Render("its own paper ")+st.Render(core.FS(a.Paper, 4)+" "+m.g("◎", "SOL"))+t.Lbl.Render(" (p)"))
		}
		return out
	}
	if p.Unsupported() { // the word and the why, never a number
		out := []string{t.Warn.Render("unsupported")}
		if p.Why != "" {
			out = append(out, wrap(p.Why, 7, t.Dim)...)
		}
		return out
	}
	violet := lipgloss.NewStyle().Foreground(t.Violet)
	pmoney := func(v float64, d int) string {
		st := violet.Bold(true)
		if v < 0 {
			st = t.Neg
		}
		return st.Render(core.FS(v, d))
	}
	const lw = 8
	var out []string
	pv := t.Dim.Render(m.g("—", "-"))
	if p.HasPaper {
		pv = pmoney(p.Paper, 4)
		if p.HasSigma {
			pv += t.Lbl.Render(" "+m.g("±", "+-")+" ") + violet.Render(core.F(p.Sigma, 4))
		}
		pv += t.Lbl.Render(" " + m.g("◎", "SOL"))
	}
	out = append(out, m.kv("paper", lw, pv))
	if p.Mode == "live" {
		lv := t.Dim.Render(m.g("—", "-") + " none paired yet")
		if p.HasLive {
			lv = t.Money(int64(math.Round(p.Live*core.LAM)), true, false).Render(core.FS(p.Live, 4)+" "+m.g("◎", "SOL")) + t.Lbl.Render(" paired")
		}
		out = append(out, m.kv("live", lw, lv))
		pf := m.g("—", "-")
		if p.HasPFills {
			pf = core.F(p.PFills, 1)
		}
		out = append(out, m.kv("fills", lw, t.Val.Render(core.IC(p.Fills))+t.Lbl.Render(" live · ")+violet.Render(pf)+t.Lbl.Render(" paper")))
		out = append(out, m.kv("windows", lw, t.Val.Render(core.IC(p.Windows))+t.Lbl.Render(" · "+core.IC(p.Pairs)+" paired")))
		if p.Mixed { // the lines above are its live period; the whole run (log windows too) stays visible
			ws := t.Dim.Render(m.g("—", "-"))
			if p.HasWhole {
				ws = pmoney(p.Whole, 4) + t.Lbl.Render(" "+m.g("◎", "SOL"))
			}
			out = append(out, m.kv("whole", lw, ws+t.Lbl.Render(" incl. log")))
			// when: the first and newest window of each mode (an arm that went live -> log -> live: the ranges overlap)
			lg := "log " + core.IC(p.LogN) + " windows"
			if p.LogT0 > 0 {
				lg = "log " + x.t12Range(p.LogT0, p.LogT1) + " " + m.g("·", "|") + " " + core.IC(p.LogN) + " windows"
			}
			out = append(out, t.Dim.Render(cut(lg, max(10, iw))))
			if p.LiveT0 > 0 {
				out = append(out, t.Dim.Render(cut("live "+x.t12Range(p.LiveT0, p.LiveT1), max(10, iw))))
			}
		}
	} else {
		wf := m.g("—", "-")
		if p.HasWould {
			wf = core.F(p.Would, 1)
		}
		out = append(out, m.kv("would", lw, violet.Render(wf)+t.Lbl.Render(" of "+core.IC(p.Windows)+" windows")))
		if p.HasPaper && p.PerH != 0 {
			out = append(out, m.kv("per hour", lw+1, violet.Render(core.FS(p.PerH, 3)+"/h")))
		}
	}
	if p.HasBlocked && p.Blocked > 0 {
		bs := t.Val.Render(core.IC(p.Blocked)) + t.Lbl.Render(" windows")
		if p.HasSaved {
			bs += t.Lbl.Render(" · saved ") + t.Money(int64(math.Round(p.Saved*core.LAM)), true, false).Render(core.FS(p.Saved, 4))
		}
		out = append(out, m.kv("blocked", lw, bs))
	}
	tr := p70Trust(p)
	ts := x.trustGlyph(p) + " " + t.Val.Render(tr)
	if tr == "" {
		ts = t.Dim.Render("(no trust label)")
	}
	switch l := p.Landing; { // the trust says borrowed: only the part of the landing that is not
	case l == "" || (tr == "borrowed" && strings.HasPrefix(l, "borrowed") && strings.Trim(strings.TrimPrefix(l, "borrowed"), ":*|") == ""):
	case tr == "borrowed":
		ts += t.Lbl.Render(" · " + strings.TrimPrefix(l, "borrowed:"))
	default:
		ts += t.Lbl.Render(" · landing " + l)
	}
	out = append(out, m.kv("trust", lw, ts))
	if n := p70Notes[tr]; n != "" && !x.short {
		out = append(out, wrap(n, 2, t.Dim)...)
	}
	if p.Counted {
		out = append(out, wrap(fmt.Sprintf("counted from %d windows: no status yet", p.Windows), 2, t.Warn)...)
	}
	if p.Stale {
		out = append(out, wrap("from before the restart (no status since)", 2, t.Warn)...)
	}
	return out
}

// t12Range: "7:41–8:45 PM" (one AM / PM when both share it), "11:50 AM–12:10 PM".
func (x *V2) t12Range(a, b int64) string {
	sa, sb := core.T12(float64(a), false), core.T12(float64(b), false)
	if sa == sb {
		return sa
	}
	if len(sa) > 3 && len(sb) > 3 && sa[len(sa)-3:] == sb[len(sb)-3:] {
		sa = sa[:len(sa)-3]
	}
	return sa + x.m.g("–", "-") + sb
}

// p70BarLines: a live arm's owner's bar (each line ok / FAIL with its numbers) and the drift alarm; the panel's right note.
func (x *V2) p70BarLines(p *mon2.P70View, w int) ([]string, string) {
	m := x.m
	t := m.th
	mark := func(b mon2.P70B) string {
		switch b {
		case mon2.P70OK:
			return t.Good.Render(m.g("✓", "+")) + " " + t.Good.Render(padRight("ok", 5))
		case mon2.P70Fail:
			return t.Bad.Render(m.g("✗", "x")) + " " + t.Bad.Render(padRight("FAIL", 5))
		}
		return t.Dim.Render(m.g("◌", "~")) + " " + t.Dim.Render(padRight(m.g("—", "-"), 5))
	}
	pct := func(v float64) string { return fmt.Sprintf("%.0f%%", v*100) }
	dash := m.g("—", "-")
	var out []string
	right := ""
	b := p.Bar
	if b == nil {
		out = append(out, t.Lbl.Render(padRight("bar", 7))+t.Dim.Render(m.g("◌", "~")+" "+padRight(m.g("—", "-"), 5))+
			t.Val.Render(cut(fmt.Sprintf("not judged yet: needs 10 windows with a crossing (%d so far)", p.Windows), max(10, w-14))))
		right = t.Dim.Render("not judged")
	} else {
		live, paper, sigma := p.Live, p.Paper, p.Sigma
		if b.HasLive {
			live = b.Live
		}
		if b.HasPaper {
			paper = b.Paper
		}
		if b.HasS {
			sigma = b.Sigma
		}
		diff := paper - live
		if b.HasDiff {
			diff = b.Diff
		}
		tol := math.Max(0.15, 0.2*math.Abs(live))
		if b.HasTol {
			tol = b.Tol
		}
		z := ""
		if b.HasZ {
			z = fmt.Sprintf(" · z %+.1f", b.Z)
		}
		lbl := func(s string) string { return t.Lbl.Render(padRight(s, 7)) }
		le, ge := "≤", "≥" // the comparison as it came out
		if b.Total == mon2.P70Fail {
			le = ">"
		}
		out = append(out, cut(lbl("total")+mark(b.Total)+t.Val.Render(fmt.Sprintf("paper − live %s ◎ %s %s or 2σ %s", core.FS(diff, 3), le, core.F(tol, 3), core.F(2*sigma, 3)))+t.Lbl.Render(z), w))
		ideal := func(ok mon2.P70B, v float64, has bool, vi float64, hasI bool, what string) string {
			s := what + " " + dash
			if has {
				s = what + " " + pct(v)
			}
			if hasI {
				cmp := ge
				if ok == mon2.P70Fail {
					cmp = "<"
				}
				s += fmt.Sprintf(" %s %s (ideal %s − 5)", cmp, pct(vi-0.05), pct(vi))
			}
			return s
		}
		out = append(out, cut(lbl("sign")+mark(b.Sign)+t.Val.Render(ideal(b.Sign, b.SameSign, b.HasSame, b.SignIdeal, b.HasSignI, "same sign")), w))
		out = append(out, cut(lbl("agree")+mark(b.Agree)+t.Val.Render(ideal(b.Agree, b.AgreeC, b.HasAgree, b.AgreeIdeal, b.HasAgreeI, "fill agreement")), w))
		rs := "fill rate " + dash
		if b.HasRate {
			rs = fmt.Sprintf("fill rate %+.0f%% (paper vs live, ±15%%)", b.RateRel*100)
		}
		out = append(out, cut(lbl("rate")+mark(b.Rate)+t.Val.Render(rs), w))
		n := fmt.Sprintf("%d windows", b.N)
		switch b.Owner {
		case mon2.P70OK:
			right = t.Good.Render(m.g("✓", "+")+" inside") + t.Lbl.Render(" · "+n)
		case mon2.P70Fail:
			right = t.Bad.Render(m.g("✗", "x")+" OUTSIDE") + t.Lbl.Render(" · "+n)
		default:
			right = t.Dim.Render("not judged · " + n)
		}
	}
	// the drift alarm: the status's flag and the newest paper_drift (scope, z, its numbers)
	d := p.DriftRec
	ds := t.Lbl.Render(padRight("drift", 7))
	if p.DriftOn {
		ds += t.Bad.Render(m.g("▲", "!") + " " + padRight("ON", 5))
	} else {
		ds += t.Dim.Render(m.g("○", ".") + " " + padRight("off", 5))
	}
	if d != nil { // the newest paper_drift: scope, z, when, then its live / paper
		on := "off"
		if d.Alarm {
			on = "on"
		}
		s := "alarm " + on + " " + core.T12(float64(d.T), false) + " · " + strings.ReplaceAll(d.Scope, "_", " ")
		if d.HasZ {
			s += fmt.Sprintf(" · z %+.1f", d.Z)
		}
		if p.Alarms > 0 {
			s += fmt.Sprintf(" · raised %d×", p.Alarms)
		}
		s += " · live " + core.FS(d.Live, 3) + " / paper " + core.FS(d.Paper, 3)
		st := t.Val
		if p.DriftOn {
			st = t.Bad
		}
		ds += st.Render(s)
	} else if p.DriftOn {
		ds += t.Bad.Render("alarm on (the status's flag)")
	} else {
		ds += t.Val.Render("no alarm")
	}
	out = append(out, cut(ds, w))
	return out, right
}
