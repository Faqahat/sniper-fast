package ui2

import (
	"fmt"
	"strings"

	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"

	"dipmon/internal/core"
	"dipmon/internal/ui"
)

// glyphs (ASCII fallbacks with --ascii)
type glyphs struct {
	Live, Log, Off, Need, Earn, Neutral, Cost, Sol, Dot, Sel, Dash, Arrow string
}

var uniG = glyphs{Live: "●", Log: "◐", Off: "○", Need: "▲", Earn: "✓", Neutral: "~", Cost: "✗", Sol: "◎", Dot: "·", Sel: "▸", Dash: "—", Arrow: "→"}
var ascG = glyphs{Live: "*", Log: "o", Off: ".", Need: "!", Earn: "+", Neutral: "~", Cost: "x", Sol: "SOL", Dot: "|", Sel: ">", Dash: "-", Arrow: "->"}

// width-aware helpers
func sw(s string) int { return ansi.StringWidth(s) }

func padR(s string, n int) string {
	if d := n - sw(s); d > 0 {
		return s + strings.Repeat(" ", d)
	}
	return s
}

func padL(s string, n int) string {
	if d := n - sw(s); d > 0 {
		return strings.Repeat(" ", d) + s
	}
	return s
}

// fit cuts s to w cells (an ellipsis when cut) and pads it.
func fit(s string, w int) string {
	if w <= 0 {
		return ""
	}
	if sw(s) > w {
		s = ansi.Truncate(s, w, "…")
	}
	return padR(s, w)
}

// cutTo cuts without padding.
func cutTo(s string, w int) string {
	if w <= 0 {
		return ""
	}
	if sw(s) > w {
		return ansi.Truncate(s, w, "…")
	}
	return s
}

// lr: left and right parts on one line of w cells.
func lr(l, r string, w int) string {
	gap := w - sw(l) - sw(r)
	if gap < 1 {
		return cutTo(l+" "+r, w)
	}
	return l + strings.Repeat(" ", gap) + r
}

// block pads / cuts s to exactly h lines of w cells.
func block(s string, w, h int) string {
	ls := strings.Split(s, "\n")
	if len(ls) > h {
		ls = ls[:h]
	}
	for i := range ls {
		ls[i] = fit(ls[i], w)
	}
	for len(ls) < h {
		ls = append(ls, strings.Repeat(" ", w))
	}
	return strings.Join(ls, "\n")
}

// sol: a signed SOL amount (3 decimals).
func sol(lam int64) string { return core.Sol(lam, true, 3, true) }

func solF(x float64) string { return core.FS(x, 3) }

// money style for lamports / SOL
func money(t *ui.Theme, lam int64) lipgloss.Style { return t.Money(lam, true, false) }

func moneyF(t *ui.Theme, x float64) lipgloss.Style {
	return t.Money(int64(x*1e9), true, false)
}

func pct(x float64) string { return fmt.Sprintf("%+.0f%%", x) }

func ic(n int64) string { return core.IC(n) }

// dur: "1h40" / "25m" / "2d 3h".
func dur(sec float64) string {
	if sec < 0 {
		sec = 0
	}
	m := int64(sec / 60)
	switch {
	case m < 60:
		return fmt.Sprintf("%dm", m)
	case m < 48*60:
		return fmt.Sprintf("%dh%02d", m/60, m%60)
	}
	return fmt.Sprintf("%dd %dh", m/1440, (m%1440)/60)
}

func ansiStrip(s string) string { return ansi.Strip(s) }
