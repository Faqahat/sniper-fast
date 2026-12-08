package mon2

// The regular (M2 / IMIT1) buys as an ARMS row, "REGULAR" (key "reg", the trades' arm key; control key "regular"): a REACTIVE
// arm (the engine picks on a dump it has seen, then buys or paper-lands 60 ms later: snipe_engine regpaper.rs, regctl.rs). Its
// paper is the engine's own paper tracker (dip24 regpaper.rs): regular_paper_pick (a pick), regular_paper_fill (filled, or a
// no-fill: the guard, 0.5 mSOL), regular_paper_exit (gross / net after its costs); the net = the exits' net - 0.5 mSOL per no-fill,
// as the status line's "REGULAR PAPER: ... paper P&L .. net". Without the records (an older journal) the text log's status part
// (v1's D24 RegPaper) gives the numbers. Its mode: the control state's "regular", else the text log's REGULAR KEY / DIP REGULAR,
// else run_start's "regular" (--dip-regular). Live = the run's real regular buys (TRADES "REG", "kind": "reg"; part of NET).
// The row is on ARMS only (NOW keeps no regular line: the owner's v2 NOW); ARMS' TOTAL live stays NET's pre-send (no REGULAR).
//
// Also dip71's LEADCOPY (key "lc"): its lc_status's mode (a log-mode row appears from its records' count, like MC1).

import (
	"encoding/json"
	"fmt"

	"dipmon/internal/core"
)

// RegAcc: the regular buys' paper records and the run's start mode.
type RegAcc struct {
	Start                             string // run_start's "regular": live | paper | off ("" = not in the record)
	Picks, Fills, NoFill, Exits, Wins int64
	Gross, Net                        int64 // lamports (Net: - 0.5 mSOL per no-fill, the engine's)
	Spend                             int64 // the newest pick's spend (the paper's size)
	Ms                                int64 // the paper's landing delay after the pick (ms)
}

// the engine's cost of a paper no-fill (regpaper.rs NOFILL_COST)
const regNoFillCost = 500_000

// regFeed: the regular paper records (true = consumed) and run_start's / lc_status's modes (not consumed).
func (A *Acc) regFeed(e string, line []byte) bool {
	switch e {
	case "run_start":
		var o struct {
			Regular string `json:"regular"`
		}
		if json.Unmarshal(line, &o) == nil && o.Regular != "" {
			A.Reg.Start = o.Regular
		}
		return false
	case "lc_status":
		var o struct {
			Mode string `json:"mode"`
		}
		if json.Unmarshal(line, &o) == nil && o.Mode != "" {
			A.LCMode = o.Mode
		}
		return false
	case "regular_paper_pick":
		var o struct {
			T     int64 `json:"t"`
			Spend int64 `json:"spend"`
			Ms    int64 `json:"paper_ms"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		A.seeT(o.T)
		A.Reg.Picks++
		if o.Spend > 0 {
			A.Reg.Spend = o.Spend
		}
		if o.Ms > 0 {
			A.Reg.Ms = o.Ms
		}
		return true
	case "regular_paper_fill":
		var o struct {
			Mint   string `json:"mint"`
			Filled bool   `json:"filled"`
			Why    string `json:"why"`
			Before struct {
				T int64 `json:"t"`
			} `json:"before"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		t := o.Before.T
		if t == 0 {
			t = A.LastT
		}
		A.seeT(t)
		if o.Filled {
			A.Reg.Fills++
			return true
		}
		A.Reg.NoFill++
		A.Reg.Net -= regNoFillCost
		A.paperOf("reg").add(t, o.Mint, -regNoFillCost/lamF, false, o.Why)
		return true
	case "regular_paper_exit":
		var o struct {
			Mint  string `json:"mint"`
			Gross int64  `json:"gross"`
			Net   int64  `json:"net"`
			Why   string `json:"why"`
			TSell int64  `json:"t_sell"`
			TDec  int64  `json:"t_decision"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		t := o.TSell
		if t == 0 {
			t = o.TDec
		}
		if t == 0 {
			t = A.LastT
		}
		A.seeT(t)
		A.Reg.Exits++
		A.Reg.Gross += o.Gross
		A.Reg.Net += o.Net
		if o.Net > 0 {
			A.Reg.Wins++
		}
		A.paperOf("reg").add(t, o.Mint, float64(o.Net)/lamF, true, o.Why)
		return true
	}
	return false
}

// regRow: the REGULAR row (nil: the run shows no regular buy, no paper of it and no mode).
func (b *Board) regRow(v *core.View, A *Acc) *ArmRow {
	R := &A.Reg
	d := v.D24
	mode := ""
	if m, ok := ctlModes(v)[ctlKey("reg")]; ok {
		mode = m
	}
	switch {
	case mode != "":
	case d != nil && d.RegKey.Has:
		mode = d.RegKey.Mode
	case d != nil && d.RegMode != "":
		mode = d.RegMode
	case R.Start != "":
		mode = R.Start
	}
	var n, w, live int64
	for _, t := range b.Trades {
		if t.Arm == "reg" && t.HasPnl {
			n++
			live += t.Pnl
			if t.Pnl > 0 {
				w++
			}
		}
	}
	recs := R.Picks > 0 || R.Exits > 0 || R.NoFill > 0
	textP := d != nil && d.HasRegP
	if mode == "" && n == 0 && !recs && !textP {
		return nil
	}
	if mode == "" {
		mode = "paper"
		if n > 0 {
			mode = "live"
		}
	}
	r := &ArmRow{Key: "reg", Name: armName("reg"), Desc: armDesc["reg"], Type: ArmType("reg"), Mode: normMode(mode)}
	for i, x := range armOrder {
		if x == "reg" {
			r.order = i
		}
	}
	if n > 0 {
		r.Fills, r.Wins, r.Live, r.HasLive = n, w, live, true
	}
	switch {
	case recs:
		r.Would, r.HasWould = R.Fills, true
		r.Paper, r.HasPaper = float64(R.Net)/lamF, true
		r.PaperWhy = "the engine's paper tracker: net of its costs, at the start's size"
	case textP:
		r.Would, r.HasWould = d.RegP.Fills, true
		r.Paper, r.HasPaper = d.RegP.Net, true
		r.PaperWhy = "the status line's REGULAR PAPER net"
	}
	if d != nil && d.RegKey.Has {
		switch {
		case d.RegKey.Latch != "": // the ▲ held icon on ARMS (its NEEDS YOU line is v1's alert)
			r.Status = "back to paper: budget " + d.RegKey.Latch + " reached"
		case d.RegKey.Held:
			r.Status = "HELD at paper: a live key at the first read"
		}
	}
	switch {
	case r.Mode == "LIVE" || r.Mode == "PROBE":
		r.Count = fmt.Sprintf("%d fills %dW", r.Fills, r.Wins)
		if r.Fills == 0 && r.HasWould {
			r.Count = fmt.Sprintf("0 fills · %d would", r.Would)
		}
	case r.HasWould:
		r.Count = fmt.Sprintf("%d would", r.Would)
	}
	return r
}

// regSetup: the REGULAR card's setup line (the paper's size and landing delay; the live size of the key).
func regSetup(v *core.View, A *Acc) string {
	s := ""
	if A.Reg.Spend > 0 {
		s = core.F(float64(A.Reg.Spend)/lamF, 2) + " ◎ paper size"
		if A.Reg.Ms > 0 {
			s += fmt.Sprintf(" · lands %d ms after the pick", A.Reg.Ms)
		}
	}
	if d := v.D24; d != nil && d.RegKey.Has && d.RegKey.Size > 0 {
		if s != "" {
			s += " · "
		}
		s += core.F(float64(d.RegKey.Size)/lamF, 2) + " ◎ live size"
	}
	return s
}

// regBudgets: the regular key's lifetime budgets (dip62r, from the text log's REGULAR KEY part).
func regBudgets(v *core.View) []Budget {
	d := v.D24
	if d == nil || !d.RegKey.Has {
		return nil
	}
	k := d.RegKey
	var out []Budget
	if k.FillsMax > 0 {
		out = append(out, Budget{"fills", float64(k.Fills), float64(k.FillsMax), ""})
	}
	if k.FeeCap > 0 {
		out = append(out, Budget{"failed-buy fees", float64(k.FeeUsed) / lamF, float64(k.FeeCap) / lamF, "◎"})
	}
	if k.LossCap > 0 {
		out = append(out, Budget{"realized loss", float64(max(0, -k.Realized)) / lamF, float64(k.LossCap) / lamF, "◎"})
	}
	return out
}
