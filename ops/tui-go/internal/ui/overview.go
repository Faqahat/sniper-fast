package ui

import (
	"fmt"
	"image/color"
	"math"
	"strings"
	"time"

	"charm.land/bubbles/v2/progress"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"

	"dipmon/internal/core"
)

// ------------------------------------------------------------------------------------------------- money text

// money is "+0.1234 SOL  +$12.34" (the primary unit first, colored; the other dim).
func (m *Model) money(lam int64, ok bool, d int) string {
	t := m.th
	if !ok {
		return t.Lbl.Render(core.G.Dash)
	}
	st := t.Money(lam, true, false)
	s := core.Sol(lam, true, d, true) + " SOL"
	u := "USD n/a"
	if m.view.Price != 0 {
		u = core.Usd(lam, true, m.view.Price, true, 2)
	}
	if m.usdFirst && m.view.Price != 0 {
		return st.Render(u) + t.Lbl.Render("  "+s)
	}
	return st.Render(s) + t.Lbl.Render("  "+u)
}

// bal is a balance without a sign: "5.5201 SOL  $1,035.20".
func (m *Model) bal(lam int64, ok bool, d int, st lipgloss.Style) string {
	t := m.th
	if !ok {
		return t.Lbl.Render(core.G.Dash)
	}
	s := core.F(float64(lam)/core.LAM, d) + " SOL"
	u := core.UsdAmt(lam, true, m.view.Price, false)
	if m.usdFirst && m.view.Price != 0 {
		return st.Render(u) + t.Lbl.Render("  "+s)
	}
	return st.Render(s) + t.Lbl.Render("  "+u)
}

// ------------------------------------------------------------------------------------------------- gauges

// bar is a gradient progress bar (Bubbles progress, static ViewAs), cached by its filled cells: a gradient bar renders
// every cell with its own style, and it only changes when a cell fills.
func (m *Model) bar(frac float64, w int, stops ...color.Color) string {
	if w < 2 {
		return ""
	}
	frac = math.Max(0, math.Min(1, frac))
	key := fmt.Sprintf("%d|%d|%v|%v|%v", w, int(math.Round(frac*float64(w))), m.ascii, m.th.Mono, stops)
	if s, ok := m.barCache[key]; ok {
		return s
	}
	out := m.barRaw(frac, w, stops...)
	if len(m.barCache) > 256 {
		m.barCache = map[string]string{}
	}
	m.barCache[key] = out
	return out
}

func (m *Model) barRaw(frac float64, w int, stops ...color.Color) string {
	full, empty := '━', '─'
	if m.ascii {
		full, empty = '=', '-'
	}
	opts := []progress.Option{progress.WithWidth(w), progress.WithoutPercentage(), progress.WithFillCharacters(full, empty)}
	if !m.th.Mono {
		if len(stops) == 0 {
			stops = []color.Color{m.th.Violet, m.th.Pink}
		}
		opts = append(opts, progress.WithColors(stops...), progress.WithScaled(true))
	}
	p := progress.New(opts...)
	if m.th.Mono {
		p.FullColor, p.EmptyColor = lipgloss.NoColor{}, lipgloss.NoColor{}
	} else {
		p.EmptyColor = m.th.Border
	}
	return p.ViewAs(frac)
}

// riskBar is a gauge whose color moves green -> yellow -> red as risk grows (frac = risk 0..1).
func (m *Model) riskBar(left float64, w int) string {
	t := m.th
	var stops []color.Color
	switch {
	case left > 0.6:
		stops = []color.Color{t.Green, t.Green}
	case left > 0.3:
		stops = []color.Color{t.Yellow, t.Green}
	default:
		stops = []color.Color{t.Red, t.Yellow}
	}
	return m.bar(left, w, stops...)
}

// usageBar fills with use (0..1): green, then yellow past 60%, red past 85%.
func (m *Model) usageBar(used float64, w int) string {
	t := m.th
	var stops []color.Color
	switch {
	case used > 0.85:
		stops = []color.Color{t.Yellow, t.Red}
	case used > 0.6:
		stops = []color.Color{t.Green, t.Yellow}
	default:
		stops = []color.Color{t.Green, t.Green}
	}
	return m.bar(used, w, stops...)
}

// ------------------------------------------------------------------------------------------------- hero

// heroValue is the displayed run P&L in SOL (the spring's position while it rolls).
func (m *Model) heroValue() float64 {
	if m.anim && m.heroInit {
		return m.heroPos
	}
	return float64(m.heroTotal()) / core.LAM
}

// heroTotal: what the big digits show, in lamports: the run's NET, plus the pools' own book in a run with pool trades (the whole wallet).
func (m *Model) heroTotal() int64 { return m.view.Total + m.heroAdd }

func (m *Model) heroStyle() lipgloss.Style {
	t := m.th
	v := m.view
	st := t.Money(v.Total+m.heroAdd, true, true)
	if m.anim && !m.flashAt.IsZero() && m.now().Sub(m.flashAt) < 900*time.Millisecond && !t.Mono {
		c := t.Green
		if m.toastAmt < 0 {
			c = t.Red
		}
		st = lipgloss.NewStyle().Foreground(lipgloss.Lighten(c, 0.25)).Bold(true)
	}
	return st
}

// toast is the small fading "+0.047" next to the hero's title.
func (m *Model) toast() string {
	if !m.anim || m.toastAt.IsZero() {
		return ""
	}
	age := m.now().Sub(m.toastAt)
	if age >= animSpan || m.toastAmt == 0 {
		return ""
	}
	t := m.th
	c := t.Green
	sym := m.g("▲", "^")
	if m.toastAmt < 0 {
		c, sym = t.Red, m.g("▼", "v")
	}
	if !t.Mono {
		k := float64(age) / float64(animSpan)
		c = lipgloss.Blend1D(10, c, t.Faint)[min(9, int(k*10))]
	}
	return lipgloss.NewStyle().Foreground(c).Bold(true).Render(sym + " " + core.Sol(m.toastAmt, true, 4, true))
}

// heroLines: the run P&L in big numerals (u swaps which unit is the giant one), per hour, pre-send vs regular.
func (m *Model) heroLines(cw int, rows int, extra bool) []string {
	t := m.th
	v := m.view
	x := m.heroValue()
	solTxt := core.FS(x, 3)
	if math.Abs(x) >= 1000 {
		solTxt = core.FS(x, 1)
	}
	usdTxt := ""
	if v.Price != 0 {
		u := x * v.Price
		usdTxt = core.FS(u, 2)
		if math.Abs(u) >= 1e6 {
			usdTxt = core.FS(u, 0)
		}
	}
	pt, pu, qt, qu := solTxt, "SOL", usdTxt, "USD"
	if m.usdFirst && usdTxt != "" {
		pt, pu, qt, qu = usdTxt, "USD", solTxt, "SOL"
	}
	st := m.heroStyle()
	var out []string
	P := bigText(pt, rows, m.ascii)
	for i, r := range P {
		l := st.Render(r)
		if i == len(P)-1 {
			l += t.Lbl.Render("  " + pu)
		}
		out = append(out, l)
	}
	if qt != "" {
		Q := bigText(qt, rows, m.ascii) // SOL and USD at equal weight; u swaps which comes first
		qs := st
		if !t.Mono {
			qs = st.Faint(false).Bold(false)
		}
		for i, r := range Q {
			l := qs.Render(r)
			if i == len(Q)-1 {
				l += t.Lbl.Render("  " + qu)
			}
			out = append(out, l)
		}
	} else {
		out = append(out, t.Lbl.Render("USD n/a"))
	}
	if !extra {
		return out
	}
	ph := int64(0)
	if v.HasPerHour {
		ph = int64(v.PerHour)
	}
	out = append(out, m.kv("per hour", 10, m.money(ph, v.HasPerHour, 4)))
	ps, rg := v.PS, v.Reg
	if v.RA.On { // dip26: the T2 windows, the regular bot, then the re-arm on its own line (they add up to the hero)
		return append(out, m.raSplit(cw, 10)...)
	}
	psTxt := t.Lbl.Render("off")
	if ps.Active {
		psTxt = t.Money(ps.Net, true, false).Render(core.SolS(ps.Net))
	}
	split := m.kv("split", 10, t.Lbl.Render("pre-send ")+psTxt+t.Lbl.Render("  regular ")+t.Money(rg.Total, true, false).Render(core.SolS(rg.Total)))
	if ansi.StringWidth(split) > cw {
		split = m.kv("split", 10, t.Lbl.Render("T2 ")+psTxt+t.Lbl.Render("  REG ")+t.Money(rg.Total, true, false).Render(core.SolS(rg.Total)))
	}
	out = append(out, split)
	return out
}

// raSplit (dip26): "split  T2 +x  regular +y" and the re-arm's own line "re-arm  +z  6 fills 3 W", each fitted to cw.
func (m *Model) raSplit(cw, lw int) []string {
	t := m.th
	v := m.view
	rg := v.Reg
	t2 := t.Money(v.T2.Net, true, false).Render(core.SolS(v.T2.Net))
	reg := t.Money(rg.Total, true, false).Render(core.SolS(rg.Total))
	split := m.kv("split", lw, t.Lbl.Render("T2 ")+t2+t.Lbl.Render("  regular ")+reg)
	if ansi.StringWidth(split) > cw {
		split = cut(m.kv("split", lw, t.Lbl.Render("T2 ")+t2+t.Lbl.Render("  REG ")+reg), cw)
	}
	ra := v.RA
	rn := t.Money(ra.Net, true, false).Render(core.SolS(ra.Net))
	line := m.kv("re-arm", lw, rn+t.Lbl.Render(fmt.Sprintf("  %d fills %d W", ra.Fills, ra.Wins)))
	if ansi.StringWidth(line) > cw {
		line = cut(m.kv("re-arm", lw, rn+t.Lbl.Render(fmt.Sprintf(" %df %dW", ra.Fills, ra.Wins))), cw)
	}
	return []string{split, line}
}

// ------------------------------------------------------------------------------------------------- run / wallet

func (m *Model) runLines(cw int) []string {
	t := m.th
	v := m.view
	var out []string
	dot, stt := m.statusDot()
	l1 := dot + " " + stt
	if v.HowEnded != "" {
		l1 += t.Lbl.Render("  " + v.HowEnded)
	}
	if v.NSess > 1 {
		if v.Scope < 0 {
			l1 += t.Lbl.Render(fmt.Sprintf("  %d sessions", v.NSess))
		} else {
			l1 += t.Lbl.Render(fmt.Sprintf("  session %d/%d", v.Scope+1, v.NSess))
		}
	}
	out = append(out, l1)
	t0 := v.TFirst
	if v.Scope >= 0 {
		t0 = v.ST0
	}
	endTxt := "?"
	endLbl := "planned"
	if v.Status == "ENDED" && v.TEnd != 0 {
		endTxt, endLbl = core.T12(float64(v.TEnd), false), "ended"
	} else if v.HasEndsAt {
		endTxt = core.T12(v.EndsAt, false)
	} else if v.NoTimeLimit {
		endTxt, endLbl = "no limit", "no time limit"
	}
	if endLbl == "no time limit" {
		out = append(out, t.Val.Render(core.T12(float64(t0), false))+t.Lbl.Render(" PKT "+m.g("→", "->")+" ")+t.Val.Render("no time limit"))
	} else {
		out = append(out, t.Val.Render(core.T12(float64(t0), false))+t.Lbl.Render(" "+m.g("→", "->")+" ")+t.Val.Render(endTxt)+t.Lbl.Render(" PKT  ("+endLbl+")"))
	}
	el := v.Elapsed
	elok := v.HasElapsed
	if v.Planned.Truthy() {
		el, elok = v.SElapsed, v.HasSElapsed
	}
	l3 := t.Lbl.Render(m.g("◷ ", "")) + t.Val.Render(core.Dur(el, elok))
	if v.Planned.Truthy() {
		l3 += t.Lbl.Render(" / " + core.Dur(v.Planned.Float()*60, true))
		frac := v.SElapsed / (v.Planned.Float() * 60)
		pct := t.Lbl.Render(fmt.Sprintf(" %3.0f%%", math.Min(frac, 9.99)*100))
		gw := cw - ansi.StringWidth(l3) - ansi.StringWidth(pct) - 2
		if gw >= 6 {
			l3 += "  " + m.bar(frac, gw) + pct
		} else {
			out = append(out, l3)
			l3 = m.bar(frac, max(6, cw-6)) + pct
		}
	}
	out = append(out, l3)
	return out
}

func (m *Model) walletLines(cw int) []string {
	t := m.th
	v := m.view
	var out []string
	if !v.HasEstNow {
		return []string{t.Lbl.Render("START BALANCE not in the log yet")}
	}
	out = append(out, m.kv("now est.", 10, m.bal(v.EstNow, true, 4, t.B)))
	out = append(out, m.kv("start", 10, m.bal(v.StartBal, true, 4, t.Val)))
	if v.HasKillLevel {
		bad := float64(v.KillDist) < 0.15*core.LAM
		ks := t.Val
		if bad {
			ks = t.Bad
		}
		line := m.kv("kill sw.", 10, ks.Render(core.F(float64(v.KillLevel)/core.LAM, 4))+t.Lbl.Render("  ")+
			ks.Render(core.F(float64(v.KillDist)/core.LAM, 3))+t.Lbl.Render(" away"))
		if v.HasLossUsed {
			gw := cw - ansi.StringWidth(line) - 2
			if gw >= 6 {
				line += "  " + m.riskBar(1-v.LossUsed, min(gw, 24))
			}
		}
		out = append(out, line)
	}
	if l := m.lockLine(cw); l != "" {
		out = append(out, l)
	}
	if v.HasBudget {
		b := m.kv("budget", 10, t.Val.Render(core.F(float64(v.BudgetLeft)/core.LAM, 3)+" SOL")+
			t.Lbl.Render(" left of "+core.F(float64(v.BudgetMax)/core.LAM, 2)+"  "+core.UsdAmt(v.BudgetLeft, true, v.Price, false)))
		if ansi.StringWidth(b) > cw {
			b = m.kv("budget", 10, t.Val.Render(core.F(float64(v.BudgetLeft)/core.LAM, 3))+t.Lbl.Render(" left of "+core.F(float64(v.BudgetMax)/core.LAM, 2)))
		}
		out = append(out, b)
	}
	return out
}

// ------------------------------------------------------------------------------------------------- the card

func (m *Model) card() core.Card {
	if m.todayOn {
		return m.todayCard
	}
	v := m.view
	sel := v.Sessions
	if v.Scope >= 0 {
		sel = []*core.Sess{v.S}
	}
	return core.CardOf(sel, nil)
}

func (m *Model) cardTitle() (string, string) {
	v := m.view
	t := m.th
	if m.todayOn {
		c := m.todayCard
		runs := make([]string, len(c.Runs))
		for i, r := range c.Runs {
			runs[i] = fmt.Sprint(r)
		}
		r := "runs " + strings.Join(runs, ", ")
		if c.Loading > 0 {
			r += fmt.Sprintf(" (+%d loading)", c.Loading)
		}
		return "TODAY " + m.g("·", "|") + " " + c.Label, t.Lbl.Render(r)
	}
	ttl := "THIS RUN"
	if v.HasRun {
		ttl += " " + m.g("·", "|") + " " + v.Region + " r" + fmt.Sprint(v.Run)
	}
	return ttl, t.Lbl.Render("s: today")
}

// athLines: the scope's ATH (the highest P&L of the series the chart draws: the run's, or the day's with s) in green,
// its low in red, and the drawdown from the ATH now; SOL and USD (u swaps them) and the minute in 12-hour PKT, each in
// the longest form that fits cw cells. ok is false while the series has not moved.
func (m *Model) athLines(lw int, suffix string, cw int) (ath, low, from, fromShort string, ok bool) {
	s := m.pnl()
	if !s.Ok() {
		return
	}
	a, at := s.ATH()
	l, lt := s.Low()
	if a == 0 && l == 0 {
		return
	}
	t := m.th
	pr := m.view.Price
	// forms: 0 "+0.606 SOL  $113.51", 1 "+0.606 SOL $113.51", 2 "+0.606 $113.51", 3 "+0.606 SOL"
	val := func(x int64, form int) string {
		so := core.SolAuto(x)
		if form != 2 {
			so += " SOL"
		}
		if pr == 0 || form == 3 {
			return t.Money(x, true, true).Render(so)
		}
		gap := "  "
		if form > 0 {
			gap = " "
		}
		us := core.Usd(x, true, pr, x < 0, 2)
		if m.usdFirst {
			return t.Money(x, true, true).Render(us) + gap + t.Money(x, true, false).Render(so)
		}
		return t.Money(x, true, true).Render(so) + gap + t.Money(x, true, false).Render(us)
	}
	// one form for both lines (the first where both fit), so they stay aligned
	line := func(label string, x int64, tns float64, form int, tight bool) string {
		sep := t.Lbl.Render(" " + m.g("·", "|") + " ")
		if form > 0 {
			sep = t.Lbl.Render(" ")
		}
		if tight {
			return t.Lbl.Render(label+" ") + val(x, form) + sep + t.Lbl.Render(core.T12(tns, false))
		}
		return m.kv(label, lw, val(x, form)+sep+t.Lbl.Render(core.T12(tns, false)))
	}
	found := false
	for form := 0; form < 4 && !found; form++ {
		for _, tight := range []bool{false, true} {
			ath, low = line("ATH"+suffix, a, at, form, tight), line("Low"+suffix, l, lt, form, tight)
			if ansi.StringWidth(ath) <= cw && ansi.StringWidth(low) <= cw {
				found = true
				break
			}
		}
	}
	ath, low = cut(ath, cw), cut(low, cw)
	f := s.FromATH()
	if f == 0 {
		from = m.kv("from ATH", lw, t.Pos.Render("at the ATH"))
		fromShort = t.Pos.Render("at the ATH")
	} else {
		from = m.kv("from ATH", lw, val(f, 0))
		if ansi.StringWidth(from) > cw {
			from = m.kv("from ATH", lw, val(f, 3))
		}
		fromShort = t.Lbl.Render("from ATH ") + t.Money(f, true, false).Render(core.SolAuto(f))
	}
	return ath, low, cut(from, cw), fromShort, true
}

// cardLines: the card (rows > 0: at most that many lines when it can be done by merging the txns and the volume,
// then by putting "from ATH" beside the ATH).
func (m *Model) cardLines(cw int, compact bool, rows int) []string {
	t := m.th
	c := m.card()
	pr := m.view.Price
	pm := func(lam int64, st lipgloss.Style, neg bool) string {
		s := core.F(float64(lam)/core.LAM, 4)
		if neg && lam != 0 {
			s = "-" + s
		} else if !neg && lam != 0 {
			s = "+" + s
		}
		u := "$" + core.FC(float64(lam)/core.LAM*pr, 2)
		if pr == 0 {
			u = "USD n/a"
		}
		if m.usdFirst && pr != 0 {
			return st.Render(u) + t.Lbl.Render("  "+s+" SOL")
		}
		return st.Render(s+" SOL") + t.Lbl.Render("  "+u)
	}
	var out []string
	if compact {
		out = append(out, t.Lbl.Render("profit ")+pm(c.Profit, t.PosB, false)+t.Lbl.Render("   loss ")+pm(c.Loss, t.NegB, true))
	} else {
		out = append(out, m.kv("Profit", 9, pm(c.Profit, t.PosB, false)))
		out = append(out, m.kv("Loss", 9, pm(c.Loss, t.NegB, true)))
	}
	txns := t.Lbl.Render("buy ") + t.Pos.Render(fmt.Sprint(c.Buys)) + t.Lbl.Render(" / sell ") + t.Neg.Render(fmt.Sprint(c.Sells))
	out = append(out, m.kv("Txns", 9, txns))
	txnsAt := len(out) - 1
	volS := t.Pos.Render(core.FC(float64(c.BuySol)/core.LAM, 1)) + t.Lbl.Render(" / ") + t.Neg.Render(core.FC(float64(c.SellSol)/core.LAM, 1))
	vol := volS + t.Lbl.Render(" SOL")
	if pr != 0 {
		vu := t.Lbl.Render(" "+m.g("·", "|")+" ") + t.Pos.Render(core.UsdAmt(c.BuySol, true, pr, true)) + t.Lbl.Render(" / ") + t.Neg.Render(core.UsdAmt(c.SellSol, true, pr, true))
		if ansi.StringWidth(vol+vu)+9 <= cw {
			vol += vu
		}
	}
	volAt := -1
	if !compact {
		out = append(out, m.kv("Volume", 9, vol))
		volAt = len(out) - 1
		dot := t.Dim.Render("  " + m.g("·", "|") + "  ")
		if cw < 44 {
			dot = t.Dim.Render(" " + m.g("·", "|") + " ")
		}
		var x []string
		if wr, ok := c.WinRate(); ok {
			x = append(x, t.Lbl.Render("win ")+t.Val.Render(core.F(wr*100, 0)+"%"))
		}
		aw, okw := c.AvgWin()
		al, okl := c.AvgLoss()
		avg := ""
		if okw || okl {
			a, b := core.G.Dash, core.G.Dash
			if okw {
				a = core.Sol(aw, true, 4, true)
			}
			if okl {
				b = core.Sol(-al, true, 4, true)
			}
			avg = t.Lbl.Render("avg ") + t.Pos.Render(a) + t.Lbl.Render(" / ") + t.Neg.Render(b)
		}
		pf := ""
		if p, ok := c.PF(); ok {
			pf = t.Lbl.Render("PF ") + t.Val.Render(core.F(p, 2))
		}
		one := strings.Join(nonEmpty(append(x, avg, pf)...), dot)
		if ansi.StringWidth(one) <= cw {
			out = append(out, one)
		} else {
			out = append(out, strings.Join(nonEmpty(append(x, pf)...), dot))
			if avg != "" {
				out = append(out, avg)
			}
		}
	}
	net := t.Lbl.Render("fees "+core.Sol(-c.Fees, true, 3, true)+" "+m.g("·", "|")+" rent "+core.Sol(c.Rent, true, 3, true)+" "+m.g("→", "->")+" net ") +
		t.Money(c.Net, true, true).Render(core.SolS(c.Net))
	if ansi.StringWidth(net) > cw {
		net = t.Lbl.Render("fees "+core.Sol(-c.Fees, true, 3, true)+" rent "+core.Sol(c.Rent, true, 3, true)+" "+m.g("→", "->")+" ") +
			t.Money(c.Net, true, true).Render(core.SolS(c.Net))
	}
	out = append(out, net)
	if compact {
		return out
	}
	ath, low, from, fromShort, ok := m.athLines(9, "", cw)
	if !ok {
		return out
	}
	out = append(out, ath, low, from)
	if rows <= 0 || len(out) <= rows {
		return out
	}
	// merge the txns and the volume (SOL only)
	sepT := t.Lbl.Render(" " + m.g("·", "|") + " ")
	bs := t.Pos.Render(fmt.Sprint(c.Buys)) + t.Lbl.Render(" / ") + t.Neg.Render(fmt.Sprint(c.Sells))
	for _, mv := range []string{txns + sepT + vol, txns + sepT + volS + t.Lbl.Render(" SOL"), txns + sepT + t.Lbl.Render("vol ") + volS,
		bs + sepT + t.Lbl.Render("vol ") + volS} {
		if x := m.kv("Txns", 9, mv); ansi.StringWidth(x) <= cw && volAt > txnsAt {
			out[txnsAt] = x
			out = append(out[:volAt], out[volAt+1:]...)
			break
		}
	}
	if len(out) <= rows {
		return out
	}
	// "from ATH" beside the ATH, or left out (the chart's title shows it too)
	out = out[:len(out)-1]
	if x := ath + "  " + fromShort; ansi.StringWidth(x) <= cw {
		out[len(out)-2] = x
	}
	return out
}

func nonEmpty(xs ...string) []string {
	var out []string
	for _, x := range xs {
		if x != "" {
			out = append(out, x)
		}
	}
	return out
}

// gridWidth is the natural width of gridLines' layout.
func gridWidth(cells []string, rows int, sep string) int {
	if len(cells) == 0 {
		return 0
	}
	cols := (len(cells) + rows - 1) / rows
	w := ansi.StringWidth(sep) * (cols - 1)
	for k := 0; k < cols; k++ {
		cw := 0
		for r := 0; r < rows; r++ {
			if i := k*rows + r; i < len(cells) {
				cw = max(cw, ansi.StringWidth(cells[i]))
			}
		}
		w += cw
	}
	return w
}

// cfgStrip packs the config badges (the snapshot's short forms) into at most maxLines lines, grouped by block
// (pre-send, regular, routes & sending, limits, QUIET & paper) with a thin bar between the blocks.
func (m *Model) cfgStrip(w, maxLines int) []string {
	t := m.th
	v := m.view
	var out []string
	cur := ""
	bar := t.Dim.Render(m.g("│", "|"))
	for bi := range cfgBlockKeys {
		first := true
		for _, it := range v.CfgItems {
			if blockOf(it.Key) != bi {
				continue
			}
			switch it.Key {
			case "kill", "planned", "skipcl":
				continue
			}
			seg := ""
			if it.State != "na" {
				seg = t.StateDot(it.State, m.ascii) + " "
			}
			st := t.Val
			if it.State == "na" {
				st = t.Lbl
			}
			seg += st.Render(it.Short)
			gap := "  "
			if first && cur != "" {
				gap = " " + bar + " "
			}
			first = false
			if cur != "" && ansi.StringWidth(cur)+ansi.StringWidth(gap)+ansi.StringWidth(seg) > w {
				out = append(out, cur)
				cur = ""
				if len(out) >= maxLines {
					return out
				}
			}
			if cur != "" {
				cur += gap
			}
			cur += seg
		}
	}
	if cur != "" && len(out) < maxLines {
		out = append(out, cur)
	}
	return out
}

// gridLines lays short cells into rows of aligned columns (the LIVE strip).
func gridLines(cells []string, w, rows int, sep string) []string {
	if len(cells) == 0 {
		return nil
	}
	cols := (len(cells) + rows - 1) / rows
	widths := make([]int, cols)
	for i, c := range cells {
		k := i / rows
		widths[k] = max(widths[k], ansi.StringWidth(c))
	}
	sw := ansi.StringWidth(sep)
	out := make([]string, rows)
	for r := 0; r < rows; r++ {
		var b strings.Builder
		for k := 0; k < cols; k++ {
			i := k*rows + r
			if i >= len(cells) {
				break
			}
			if k > 0 {
				b.WriteString(sep)
			}
			if k < cols-1 {
				b.WriteString(fitLine(cells[i], widths[k]))
			} else {
				b.WriteString(cells[i])
			}
		}
		out[r] = cut(b.String(), w)
		_ = sw
	}
	return out
}

// ------------------------------------------------------------------------------------------------- live

// liveCompact is LIVE in one line for the medium layout: the pre-send fills and the windows (the tries only when they
// fit), else the regular buys.
func (m *Model) liveCompact(w int) string {
	t := m.th
	v := m.view
	ps, g := v.PS, v.Reg
	sep := t.Dim.Render(" " + m.g("·", "|") + " ")
	if !ps.Active {
		nf := g.Guard + g.Lighthouse + g.Failed
		return cut(t.Lbl.Render("regular ")+t.Val.Render(fmt.Sprintf("%d buys", g.Fires))+t.Lbl.Render(" "+m.g("→", "->")+" ")+
			t.Val.Render(fmt.Sprintf("%d fills", g.Fills))+sep+t.Val.Render(fmt.Sprintf("%d failed", nf))+sep+t.Val.Render(fmt.Sprintf("%d W", g.Wins)), w)
	}
	if v.RA.On { // dip26
		return m.raCompact(w, sep)
	}
	l := t.Lbl.Render("pre-send ") + t.Val.Render(fmt.Sprintf("%d fills", ps.Fills)) + sep + t.Val.Render(fmt.Sprintf("%d W", ps.Wins))
	if ps.NReal > 0 {
		l += t.Lbl.Render(fmt.Sprintf(" %.0f%%", float64(ps.Wins)/float64(ps.NReal)*100))
	}
	if ps.Fills > 0 {
		avg := int64(float64(ps.Real) / float64(ps.Fills))
		l += sep + t.Lbl.Render("avg ") + t.Money(avg, true, false).Render(core.SolS(avg))
	}
	arm := t.Val.Render(fmt.Sprint(v.PSOpenNow))
	if v.PSOpenNow > 0 && v.Running {
		frames := []string{"⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"}
		sp := frames[m.armFrame%len(frames)]
		if m.ascii {
			sp = []string{"|", "/", "-", "\\"}[m.armFrame%4]
		}
		arm = t.Acc.Render(sp) + " " + t.B.Render(fmt.Sprint(v.PSOpenNow))
	}
	win := t.Dim.Render("   ") + t.Lbl.Render("windows ") + arm + t.Lbl.Render(" now") + sep + t.Lbl.Render(core.IC(ps.Armed)+" armed")
	tries := sep + t.Lbl.Render(core.IC(ps.Sent)+" tries")
	for _, c := range []string{l + win + tries, l + win} {
		if ansi.StringWidth(c) <= w {
			return c
		}
	}
	return cut(l, w)
}

func (m *Model) liveLines(cw int, compact bool) []string {
	t := m.th
	v := m.view
	ps, g := v.PS, v.Reg
	sep := t.Dim.Render(" " + m.g("·", "|") + " ")
	var out []string
	if ps.Active {
		label := "pre-send"
		sent := ps.Sent
		if v.RA.On { // dip26: the T2 windows here, the re-arm on its own line below
			label, ps, sent = "T2", v.T2, v.T2.Sent
		}
		l := t.Val.Render(fmt.Sprintf("%d fills", ps.Fills)) + sep + t.Val.Render(fmt.Sprintf("%d W", ps.Wins))
		if ps.NReal > 0 {
			l += t.Lbl.Render(fmt.Sprintf(" %.0f%%", float64(ps.Wins)/float64(ps.NReal)*100))
		}
		if ps.Fills > 0 {
			avg := int64(float64(ps.Real) / float64(ps.Fills))
			l += sep + t.Lbl.Render("avg ") + t.Money(avg, true, false).Render(core.SolS(avg))
		}
		out = append(out, m.kv(label, 10, l))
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
		if v.Quiet.Present {
			q := v.Quiet
			state := q.State
			stDot := map[string]string{"on": "on", "warm-up": "part"}[state]
			if stDot == "" {
				stDot = "off"
			}
			pre := m.kv("QUIET", 10, t.Val.Render(fmt.Sprintf("%d skips", ps.QSkips))+sep+t.Val.Render(fmt.Sprintf("%d stops", ps.QStops))+sep)
			rule := t.StateDot(stDot, m.ascii) + " " + t.Val.Render(state)
			if state == "warm-up" && q.HasOnAt {
				left := float64(q.OnAt)/1e9 - m.nowSec()
				rule = t.StateDot("part", m.ascii) + " " + t.Warn.Render("warm-up")
				if left > 0 { // the skip rule turns on at ... (in ...), or just the countdown when the panel is narrow
					for _, c := range []string{rule + t.Lbl.Render(" on "+core.T12(float64(q.OnAt), false)+" ("+core.Dur(left, true)+")"),
						rule + t.Lbl.Render(" "+core.Dur(left, true))} {
						if ansi.StringWidth(pre+c) <= cw {
							rule = c
							break
						}
					}
				}
			}
			out = append(out, pre+rule)
		}
	}
	if d := v.D24; d != nil && d.FeePaused && ps.Active { // dip24: the rolling 24 h fee budget paused the sender
		out = append(out, m.kv("fees 24 h", 10, t.Bad.Render("PAUSED")+t.Lbl.Render(" "+core.F(float64(d.Fee24)/core.LAM, 3)+"/"+core.F(float64(d.Bud24)/core.LAM, 2)+" SOL, no tries")))
	}
	nf := g.Guard + g.Lighthouse + g.Failed
	switch v.RegModeOf() { // dip24: regular live | paper | off
	case "paper":
		x := t.Warn.Render("PAPER") + t.Lbl.Render(" ")
		if d := v.D24; d.HasRegP {
			x += t.Val.Render(fmt.Sprintf("%d", d.RegP.Picks)) + t.Lbl.Render(" "+m.g("→", "->")+" ") + t.Val.Render(fmt.Sprintf("%d fills", d.RegP.Fills)) +
				sep + t.Lbl.Render("net ") + t.Money(int64(d.RegP.Net*core.LAM), true, false).Render(core.FS(d.RegP.Net, 4))
		} else {
			x += t.Lbl.Render("never sent")
		}
		out = append(out, m.kv("regular", 10, x))
	case "off":
		out = append(out, m.kv("regular", 10, t.StateDot("off", m.ascii)+t.Lbl.Render(" off (no regular buys)")))
	default:
		out = append(out, m.kv("regular", 10, t.Val.Render(fmt.Sprintf("%d buys", g.Fires))+t.Lbl.Render(" "+m.g("→", "->")+" ")+
			t.Val.Render(fmt.Sprintf("%d fills", g.Fills))+sep+t.Val.Render(fmt.Sprintf("%d failed", nf))+sep+t.Val.Render(fmt.Sprintf("%d W", g.Wins))))
	}
	if compact {
		return out
	}
	// landing: how long after the dump the fills / the regular buys landed (medians); the fills' send -> seen when the
	// records have no dump -> land
	rm, okr := core.Med(g.LandMs)
	psL := ""
	if fq, ok := m.latSummary().All.FillDL.Quantile(0.5); ok {
		psL = t.Lbl.Render("T2 ") + m.latStyle(fq).Render(latMs(core.FloatNum(fq))+" ms")
	} else if lm, okl := core.Med(ps.LandMs); okl {
		psL = t.Lbl.Render("T2 send→seen ") + t.Val.Render(core.F(lm, 0)+" ms")
	}
	if psL != "" || okr {
		l := psL
		if okr {
			if l != "" {
				l += sep
			}
			l += t.Lbl.Render("REG ") + m.latStyle(rm).Render(core.F(rm, 0)+" ms")
		}
		out = append(out, m.kv("landing", 10, l+t.Lbl.Render(" after the dump")))
	}
	if ps.Paper {
		out = append(out, m.kv("paper", 10, t.Val.Render(fmt.Sprintf("%d fills", ps.PaperFills))+t.Lbl.Render(" net ")+
			t.Money(int64(ps.PaperNet*core.LAM), true, false).Render(core.FS(ps.PaperNet, 3))+t.Lbl.Render("  vs live ")+
			t.Money(ps.Net, true, false).Render(core.Sol(ps.Net, true, 3, true))))
	}
	if g.OpenList != nil && len(g.OpenList) > 0 {
		tr := g.OpenList[len(g.OpenList)-1]
		state := "in flight"
		if tr.Res == "filled" {
			state = "holding"
		}
		out = append(out, m.kv("open", 10, t.Val.Render(core.Short(tr.Mint, 8)+" "+core.F(float64(tr.Spend.Int())/core.LAM, 2)+" SOL")+t.Warn.Render("  "+state)))
	}
	return out
}

func (m *Model) nowSec() float64 {
	if m.ctx.FixedNow != 0 {
		return m.ctx.FixedNow
	}
	return float64(m.now().UnixNano()) / 1e9
}

// ------------------------------------------------------------------------------------------------- overview

func (m *Model) scrOverview(w, bh int) string {
	if w < 70 {
		return m.overviewNarrow(w, bh)
	}
	if w < 120 {
		return m.overviewMedium(w, bh)
	}
	return m.overviewWide(w, bh)
}

// overviewWide: the hero, RUN + WALLET, the card and LIVE side by side; the config; the chart; the last trades.
func (m *Model) overviewWide(w, bh int) string {
	t := m.th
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
	run := m.runLines(inner)
	run = append(run, m.subRule("WALLET", inner))
	run = append(run, m.walletLines(inner)...)
	live := m.liveLines(inner, false)
	nExtra := 2
	if m.view.RA.On { // dip26: the re-arm's own line under the split
		nExtra = 3
	}
	base := max(len(run), len(hero)+nExtra)
	if ncols == 4 {
		base = max(base, len(live))
	}
	if bh >= 40 {
		base = max(base, 9) // tall terminals: room for the whole card (txns and volume on their own lines)
	}
	card := m.cardLines(inner, false, base)
	topH := max(base, len(card))
	// the hero: numerals at the top, per hour / split at the bottom
	extra := m.heroLines(inner, big, true)[len(hero):]
	for len(hero)+len(extra) < topH {
		hero = append(hero, "")
	}
	hero = append(hero, extra...)
	ph := topH + 2
	heroTitle := "RUN P&L"
	if m.view.Scope >= 0 {
		heroTitle += fmt.Sprintf(" · session %d", m.view.Scope+1)
	}
	ct, cr := m.cardTitle()
	// the P&L, then its card (profit / loss, the ATH and the low), then the run and the wallet, then LIVE
	panels := []string{
		m.panel(heroTitle, m.toast(), strings.Join(hero, "\n"), cw, ph),
		m.panel(ct, cr, strings.Join(card, "\n"), cw, ph),
	}
	if ncols == 4 {
		panels = append(panels, m.panel("RUN", "", strings.Join(run, "\n"), cw, ph), m.panel("LIVE", "", strings.Join(live, "\n"), lastW, ph))
	} else {
		panels = append(panels, m.panel("RUN", "", strings.Join(run, "\n"), lastW, ph))
	}
	out := []string{hcat(gap, panels...)}
	used := ph
	if ncols == 3 {
		sepS := t.Dim.Render("  " + m.g("│", "|") + "  ")
		ll := m.liveLines(w-4, false)
		if gridWidth(ll, 2, sepS) > w-4 {
			ll = m.liveLines(w-4, true)
		}
		strip := gridLines(ll, w-4, 2, sepS)
		out = append(out, m.panel("LIVE", "", strings.Join(strip, "\n"), w, len(strip)+2))
		used += len(strip) + 2
	}
	rest := bh - used
	// the config: a panel when there is room, else under a rule
	// the config in blocks (Pre-send / Regular / Routes & sending / Safety & limits / QUIET & paper): a panel when there
	// is room, else the blocks' titles are the rule
	if rest >= 24 {
		cfg := m.configBlocks(w-4, true)
		out = append(out, m.panel("CONFIG", "", strings.Join(cfg, "\n"), w, len(cfg)+2))
		used += len(cfg) + 2
	} else {
		cfg := m.configBlocks(w-1, false)
		for _, c := range cfg {
			out = append(out, " "+c)
		}
		used += len(cfg)
	}
	rest = bh - used
	chartH := max(7, min(14, rest*45/100))
	if rest-chartH < 7 {
		chartH = max(5, rest-7)
	}
	if rest >= 5 {
		out = append(out, m.chartPanel(w, min(chartH, rest)))
		used += min(chartH, rest)
	}
	if bh-used >= 3 {
		out = append(out, m.tradesPanel(w, bh-used))
	}
	return strings.Join(out, "\n")
}

// subRule: a small titled divider inside a panel ("WALLET ──────").
func (m *Model) subRule(title string, w int) string {
	t := m.th
	hr := m.g("─", "-")
	n := max(0, w-ansi.StringWidth(title)-1)
	return t.Acc.Render(title) + " " + t.Rule.Render(strings.Repeat(hr, n))
}

// overviewMedium (70..119 columns): the hero with the key figures beside it, one-line blocks, a short chart.
func (m *Model) overviewMedium(w, bh int) string {
	t := m.th
	v := m.view
	var out []string
	hero := m.heroLines(40, 3, false)
	hw := 0
	for _, l := range hero {
		hw = max(hw, ansi.StringWidth(l))
	}
	hw += 3
	ph := int64(0)
	if v.HasPerHour {
		ph = int64(v.PerHour)
	}
	ps, rg := v.PS, v.Reg
	psLabel := "pre-send"
	if v.RA.On { // dip26: T2 here, the re-arm on its own line
		ps, psLabel = v.T2, "T2"
	}
	psTxt := t.Lbl.Render("off")
	if ps.Active {
		psTxt = t.Money(ps.Net, true, false).Render(core.SolS(ps.Net)) + t.Lbl.Render(fmt.Sprintf("  %d fills %dW", ps.Fills, ps.Wins))
	}
	side := []string{
		t.PanelTitle.Render("RUN P&L") + "  " + m.toast(),
		m.kv("per hour", 10, m.money(ph, v.HasPerHour, 4)),
		m.kv(psLabel, 10, psTxt),
	}
	if v.RA.On {
		ra := v.RA
		side = append(side, m.kv("re-arm", 10, t.Money(ra.Net, true, false).Render(core.SolS(ra.Net))+t.Lbl.Render(fmt.Sprintf("  %d fills %dW", ra.Fills, ra.Wins))))
	}
	side = append(side, m.kv("regular", 10, t.Money(rg.Total, true, false).Render(core.SolS(rg.Total))+t.Lbl.Render(fmt.Sprintf("  %d buys %d fills", rg.Fires, rg.Fills))))
	suffix := ""
	if m.todayOn {
		suffix = " today"
	}
	if ath, low, _, fromShort, ok := m.athLines(10, suffix, w-hw); ok {
		if x := ath + "  " + fromShort; ansi.StringWidth(x) <= w-hw {
			ath = x
		}
		side = append(side, ath, low)
	}
	hh := max(len(hero), len(side))
	out = append(out, hcat(0, block(strings.Join(hero, "\n"), hw, hh), block(strings.Join(side, "\n"), w-hw, hh)))
	// run in one line: status, start -> end, elapsed / planned and the bar
	rl := m.runLines(w)
	runL := rl[0] + "   " + rl[1]
	if v.Planned.Truthy() {
		frac := v.SElapsed / (v.Planned.Float() * 60)
		el := t.Val.Render(core.Dur(v.SElapsed, v.HasSElapsed)) + t.Lbl.Render("/"+core.Dur(v.Planned.Float()*60, true))
		pct := t.Lbl.Render(fmt.Sprintf(" %.0f%%", math.Min(frac, 9.99)*100))
		gw := w - ansi.StringWidth(runL) - ansi.StringWidth(el) - ansi.StringWidth(pct) - 5
		if gw >= 6 {
			runL += "  " + el + "  " + m.bar(frac, min(gw, 30)) + pct
		}
	}
	out = append(out, cut(runL, w))
	if v.HasEstNow {
		x := m.kv("wallet", 8, m.bal(v.EstNow, true, 4, t.B))
		if v.HasKillDist {
			x += t.Lbl.Render("   kill sw. ") + t.Val.Render(core.F(float64(v.KillLevel)/core.LAM, 3)) + t.Lbl.Render(" "+m.g("·", "|")+" ") + t.Val.Render(core.F(float64(v.KillDist)/core.LAM, 3)) + t.Lbl.Render(" away")
		}
		if L := v.Lock; L.On { // the lock's distance (its level is in the config strip / the RUN panel at wider sizes)
			if L.Fired {
				x += t.Lbl.Render("   lock ") + t.Bad.Render("STOPPED")
			} else {
				x += t.Lbl.Render("   lock ") + t.Val.Render(core.F(float64(L.Dist)/core.LAM, 3)) + t.Lbl.Render(" away")
			}
		}
		if v.HasBudget {
			x += t.Lbl.Render("   budget ") + t.Val.Render(core.F(float64(v.BudgetLeft)/core.LAM, 3))
		}
		out = append(out, cut(x, w))
	}
	// the card in two lines
	ct, _ := m.cardTitle()
	cl := m.cardLines(w, true, 0)
	c := m.card()
	out = append(out, cut(t.AccB.Render(ct)+"  "+cl[0], w))
	out = append(out, cut(t.Lbl.Render("buy ")+t.Pos.Render(fmt.Sprint(c.Buys))+t.Lbl.Render(" / sell ")+t.Neg.Render(fmt.Sprint(c.Sells))+t.Dim.Render("   ")+cl[len(cl)-1], w))
	out = append(out, m.liveCompact(w))
	cfgN := 1
	if bh >= 28 {
		cfgN = 2
	}
	out = append(out, m.cfgStrip(w, cfgN)...)
	used := 0
	for _, x := range out {
		used += lines(x)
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
		out = append(out, m.tradesBlock(w, bh-used))
	}
	return strings.Join(out, "\n")
}

// overviewNarrow (< 70 columns, phones): one column, the P&L first.
func (m *Model) overviewNarrow(w, bh int) string {
	t := m.th
	v := m.view
	var out []string
	rl := m.runLines(w)
	// the status and start -> end in one line (how it ended is in the end banner)
	sd, stt := m.statusDot()
	st := sd + " " + stt + "  "
	if x := st + rl[1]; ansi.StringWidth(x) <= w {
		out = append(out, x)
	} else {
		out = append(out, cut(rl[0], w), cut(rl[1], w))
	}
	out = append(out, m.heroLines(w, 3, false)...)
	ph := int64(0)
	if v.HasPerHour {
		ph = int64(v.PerHour)
	}
	out = append(out, m.kv("per hour", 9, m.money(ph, v.HasPerHour, 4)))
	ps, rg := v.PS, v.Reg
	pst := t.Lbl.Render("off")
	if ps.Active {
		pst = t.Money(ps.Net, true, false).Render(core.SolS(ps.Net))
	}
	if v.RA.On { // dip26
		out = append(out, m.raSplit(w, 9)...)
	} else {
		out = append(out, m.kv("split", 9, t.Lbl.Render("T2 ")+pst+t.Lbl.Render("  REG ")+t.Money(rg.Total, true, false).Render(core.SolS(rg.Total))))
	}
	if v.HasEstNow {
		x := t.Lbl.Render(padRight("wallet", 9)) + t.B.Render(core.F(float64(v.EstNow)/core.LAM, 4))
		if v.HasKillDist {
			x += t.Lbl.Render("  kill ") + t.Val.Render(core.F(float64(v.KillDist)/core.LAM, 3)) + t.Lbl.Render(" away")
		}
		out = append(out, cut(x, w))
		if L := v.Lock; L.On {
			out = append(out, cut(t.Lbl.Render(padRight("lock", 9))+m.lockState(), w))
		}
	}
	ct, _ := m.cardTitle()
	out = append(out, m.rule(ct, "", w))
	c := m.card()
	out = append(out, cut(t.Lbl.Render("profit ")+t.PosB.Render("+"+core.F(float64(c.Profit)/core.LAM, 4))+t.Lbl.Render("  loss ")+t.NegB.Render("-"+core.F(float64(c.Loss)/core.LAM, 4)), w))
	out = append(out, cut(t.Lbl.Render(fmt.Sprintf("buy %d / sell %d", c.Buys, c.Sells))+t.Lbl.Render("  net ")+t.Money(c.Net, true, true).Render(core.SolS(c.Net)), w))
	if ath, low, from, _, ok := m.athLines(9, "", w); ok {
		out = append(out, cut(ath, w), cut(low, w), cut(from, w))
	}
	ll := m.liveLines(w, true)
	out = append(out, cut(ll[0], w))
	used := len(out)
	rest := bh - used
	if rest >= 14 {
		out = append(out, m.cfgStrip(w, 3)...)
		used = len(out)
		rest = bh - used
	}
	if rest >= 9 {
		ch := 5
		if rest >= 14 {
			ch = 6
		}
		out = append(out, m.chartBlock(w, ch, true))
		used += ch
	}
	if bh-used > 1 {
		out = append(out, m.tradesBlock(w, bh-used))
	}
	return strings.Join(out, "\n")
}

// lockState: the profit lock in a few words: "stops < -0.182 · 0.530 away" (or STOPPED).
func (m *Model) lockState() string {
	t := m.th
	L := m.view.Lock
	if L.Fired {
		return t.Bad.Render("STOPPED") + t.Lbl.Render(" (peak "+core.Sol(L.FirePeak, true, 3, true)+")")
	}
	ds := t.Val
	if L.Peak > 0 && L.Dist < int64(0.10*core.LAM) {
		ds = t.Bad
	}
	return t.Lbl.Render("stops < ") + t.Val.Render(core.Sol(L.Floor, true, 3, true)) + t.Lbl.Render(" "+m.g("·", "|")+" ") + ds.Render(core.F(float64(L.Dist)/core.LAM, 3)) + t.Lbl.Render(" away")
}

// lockLine: the RUN panel's profit-lock line (dip24): its peak, the level the run stops below and the distance; "" when off.
func (m *Model) lockLine(cw int) string {
	t := m.th
	L := m.view.Lock
	if !L.On {
		return ""
	}
	if L.Fired {
		return m.kv("lock", 10, t.Bad.Render("stopped by profit lock")+t.Lbl.Render(" peak "+core.Sol(L.FirePeak, true, 3, true)))
	}
	pk := t.Money(L.Peak, true, false).Render(core.Sol(L.Peak, true, 3, true))
	ds := t.Val
	if L.Peak > 0 && L.Dist < int64(0.10*core.LAM) {
		ds = t.Bad
	}
	short := t.Lbl.Render("< ") + t.Val.Render(core.Sol(L.Floor, true, 3, true)) + t.Lbl.Render(" "+m.g("·", "|")+" ") + ds.Render(core.F(float64(L.Dist)/core.LAM, 3)) + t.Lbl.Render(" away")
	for _, c := range []string{t.Lbl.Render("peak ") + pk + t.Lbl.Render("  ") + m.lockState(), t.Lbl.Render("pk ") + pk + t.Lbl.Render(" "+m.g("→", "->")+" ") + short, short} {
		if x := m.kv("lock", 10, c); ansi.StringWidth(x) <= cw {
			return x
		}
	}
	return m.kv("lock", 10, cut(m.lockState(), max(1, cw-10)))
}
