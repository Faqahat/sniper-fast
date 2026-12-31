package mon2

// The ARMS tab's data: every arm's live and paper money over the run (a series each), its cards, budgets, recent
// records and the stage line of a staged test. Live = v1's P&L BY ARM KIND (the card) and the arm's closed positions in
// time (the chart: realized); paper = the arm's own paper records in time at its headline rule (the chart), the card
// the section's (the same rule as the NOW grid).

import (
	"encoding/json"
	"fmt"
	"sort"
	"strconv"
	"strings"

	"dipmon/internal/core"
)

// Pt: a point of a cumulative series (time ns, SOL).
type Pt struct {
	T int64
	V float64
}

// PaperRec: one paper record (the ARMS tab's recent list).
type PaperRec struct {
	T    int64
	Mint string
	Pnl  float64
	Fill bool
	Why  string
}

// PaperAcc: an arm's paper records over the run (exact counts and sum; the series thinned past 2,000 points).
type PaperAcc struct {
	N, Fills, Wins int64
	Sum            float64
	First          int64
	Pts            []Pt
	Last           []PaperRec
}

func (p *PaperAcc) add(t int64, mint string, v float64, fill bool, why string) {
	p.N++
	if fill {
		p.Fills++
		if v > 0 {
			p.Wins++
		}
	}
	p.Sum += v
	if p.First == 0 && t > 0 {
		p.First = t
	}
	p.Pts = append(p.Pts, Pt{t, p.Sum})
	if len(p.Pts) > 2000 { // keep every other point (the last one stays exact)
		k := 0
		for i := 0; i < len(p.Pts); i += 2 {
			p.Pts[k] = p.Pts[i]
			k++
		}
		p.Pts = p.Pts[:k]
		if p.Pts[len(p.Pts)-1].T != t {
			p.Pts = append(p.Pts, Pt{t, p.Sum})
		}
	}
	p.Last = append(p.Last, PaperRec{T: t, Mint: mint, Pnl: v, Fill: fill, Why: why})
	if len(p.Last) > 8 {
		p.Last = p.Last[len(p.Last)-8:]
	}
}

func (A *Acc) paperOf(k string) *PaperAcc {
	if A.Paper == nil {
		A.Paper = map[string]*PaperAcc{}
	}
	p := A.Paper[k]
	if p == nil {
		p = &PaperAcc{}
		A.Paper[k] = p
	}
	return p
}

// sizeKey: "0.2" for 200,000,000 lamports (the paper cells' size part).
func sizeKey(lam float64) string {
	return strconv.FormatFloat(lam/1e9, 'f', -1, 64)
}

// row10Key: the paper cell "10|<size>" of the record's size, else the smallest size's row 10.
func row10Key(cells map[string]json.RawMessage, size float64) string {
	if size > 0 {
		if k := "10|" + sizeKey(size); cells[k] != nil {
			return k
		}
	}
	var ks []string
	for k := range cells {
		if strings.HasPrefix(k, "10|") {
			ks = append(ks, k)
		}
	}
	sort.Slice(ks, func(i, j int) bool {
		a, _ := strconv.ParseFloat(strings.TrimPrefix(ks[i], "10|"), 64)
		b, _ := strconv.ParseFloat(strings.TrimPrefix(ks[j], "10|"), 64)
		return a < b
	})
	if len(ks) > 0 {
		return ks[0]
	}
	return ""
}

// paperFeed: the paper records of the log arms (true = consumed).
func (A *Acc) paperFeed(e string, line []byte) bool {
	switch {
	case strings.HasPrefix(e, "presend_live_") && strings.HasSuffix(e, "_result"): // HM1, DX1, SPLIT, PD7 and its variants, later kinds
		k := strings.TrimSuffix(strings.TrimPrefix(e, "presend_live_"), "_result")
		var o struct {
			T       int64                      `json:"t"`
			Mint    string                     `json:"mint"`
			Size    float64                    `json:"size"`
			TryCost float64                    `json:"try_cost"`
			Result  string                     `json:"result"`
			Fills   map[string]json.RawMessage `json:"fills"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		A.seeT(o.T)
		v, fill := -o.TryCost, false
		if key := row10Key(o.Fills, o.Size); key != "" {
			var c struct {
				Fill bool      `json:"fill"`
				Pnl  []float64 `json:"pnl"`
			}
			if json.Unmarshal(o.Fills[key], &c) == nil && c.Fill && len(c.Pnl) >= 2 {
				v, fill = c.Pnl[1]-o.TryCost, true
			}
		}
		A.paperOf(armCanon(k)).add(o.T, o.Mint, v, fill, o.Result)
		return true
	case e == "presend_live_mh1":
		var o struct {
			T    int64  `json:"t"`
			Mint string `json:"mint"`
			End  string `json:"end"`
			Rows []struct {
				Row  int     `json:"row"`
				Fill bool    `json:"fill"`
				Pnl  float64 `json:"pnl"`
			} `json:"rows"`
			Bill [][]float64 `json:"try_bill"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		A.seeT(o.T)
		bill := 0.0
		if len(o.Bill) >= 2 && len(o.Bill[1]) >= 1 {
			bill = o.Bill[1][0]
		}
		v, fill := -bill, false
		for _, r := range o.Rows {
			if r.Row == 10 && r.Fill {
				v, fill = r.Pnl*0.8-bill, true
			}
		}
		A.paperOf("mh1").add(o.T, o.Mint, v, fill, o.End)
		return true
	case e == "presend_live_bt_paper":
		var o struct {
			T     int64  `json:"t"`
			Mint  string `json:"mint"`
			Kind  string `json:"kind"`
			Cells map[string]struct {
				Fill bool    `json:"fill"`
				Pnl  float64 `json:"pnl"`
			} `json:"cells"`
		}
		if json.Unmarshal(line, &o) != nil || (o.Kind != "bt1" && o.Kind != "bt2") {
			return true
		}
		A.seeT(o.T)
		c := o.Cells["20|0.35"]
		v := 0.0
		if c.Fill {
			v = c.Pnl
		}
		A.paperOf(o.Kind).add(o.T, o.Mint, v, c.Fill, "")
		return true
	case e == "presend_live_wf1_trig":
		var o struct {
			T    int64  `json:"t"`
			Mint string `json:"mint"`
			Rows []struct {
				Row      int     `json:"row"`
				Fillable int     `json:"fillable"`
				Paper    float64 `json:"paper_035"`
			} `json:"rows"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		A.seeT(o.T)
		v, fill := 0.0, false
		for _, r := range o.Rows {
			if r.Row == 15 && r.Fillable == 1 {
				v, fill = r.Paper/1e9, true
			}
		}
		A.paperOf("wf1").add(o.T, o.Mint, v, fill, "")
		return true
	case e == "gd_paper":
		var o struct {
			T    int64  `json:"t"`
			Mint string `json:"mint"`
			Rows []struct {
				Row  string             `json:"row"`
				Fill bool               `json:"fill"`
				Pnl  map[string]float64 `json:"pnl"`
			} `json:"rows"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		t := o.T
		if t == 0 {
			t = A.LastT
		}
		v, fill := 0.0, false
		for _, r := range o.Rows {
			if r.Row == "s30" && r.Fill {
				v, fill = r.Pnl["x100"], true
			}
		}
		A.paperOf("gd").add(t, o.Mint, v, fill, "")
		return true
	case e == "lr1_paper":
		var o struct {
			T      int64                         `json:"t"`
			Mint   string                        `json:"mint"`
			Groups map[string]map[string]float64 `json:"groups"`
		}
		if json.Unmarshal(line, &o) != nil {
			return false
		}
		A.seeT(o.T)
		g := o.Groups["S30"]
		A.paperOf("lr1").add(o.T, o.Mint, g["cal"], g["fill"] > 0, "")
		return false // LR1Info reads it too
	case e == "pf1_paper":
		var o struct {
			T     int64                      `json:"t"`
			Mint  string                     `json:"mint"`
			Fills map[string]json.RawMessage `json:"fills"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		t := o.T
		if t == 0 {
			t = A.LastT
		}
		v, fill := 0.0, false
		if key := row10Key(o.Fills, 0); key != "" {
			var c struct {
				Fill bool      `json:"fill"`
				Pnl  []float64 `json:"pnl"`
			}
			if json.Unmarshal(o.Fills[key], &c) == nil && c.Fill && len(c.Pnl) >= 2 {
				v, fill = c.Pnl[1], true
			}
		}
		A.paperOf(armCanon("pf1")).add(t, o.Mint, v, fill, "") // PF2's row (one row for PF1 / PF2)
		return true
	}
	return false
}

func (A *Acc) seeT(t int64) {
	if t > A.LastT {
		A.LastT = t
	}
}

// ------------------------------------------------------------------------------------------------- the views

// Budget: a limit of an arm (used of cap).
type Budget struct {
	Name string  `json:"name"`
	Used float64 `json:"used"`
	Cap  float64 `json:"cap"`
	Unit string  `json:"unit"`
}

// Stage: an arm's staged test against its pass line.
type Stage struct {
	Text   string  `json:"text"`
	Value  float64 `json:"value"`
	Target float64 `json:"target"`
	Pass   bool    `json:"pass"`
	Wait   bool    `json:"wait,omitempty"`   // not judged yet (too few fills)
	NoBar  bool    `json:"no_bar,omitempty"` // a stop line: no progress bar
}

// Note: a plain line under an arm's limits / stage lines (SCH: the ledger, the budget that sent it back).
type Note struct {
	Text string `json:"text"`
	Warn bool   `json:"warn,omitempty"`
}

// Recent: a live fill or a paper record of an arm.
type Recent struct {
	T    int64   `json:"t"`
	Mint string  `json:"mint"`
	Sol  float64 `json:"sol"`
	Pct  float64 `json:"pct"`
	Has  bool    `json:"has_pct"`
	Why  string  `json:"why"`
	Live bool    `json:"live"`
	// dip70: a live fill's window paper (its paper_pair's expected net, SOL)
	Paper    float64 `json:"paper,omitempty"`
	HasPaper bool    `json:"has_paper,omitempty"`
}

// ArmView: one arm on the ARMS tab.
type ArmView struct {
	ArmRow
	Line     string   `json:"line"`  // what it does, in plain words
	Setup    string   `json:"setup"` // size / tries / exit
	Since    int64    `json:"since"`
	Held     bool     `json:"held"` // budget-held or back to log
	LiveN    int      `json:"live_n"`
	LiveW    int      `json:"live_w"`
	LiveL    int      `json:"live_l"`
	PerH     float64  `json:"per_h"` // live SOL an hour
	AvgWin   float64  `json:"avg_win"`
	AvgLoss  float64  `json:"avg_loss"`
	LivePts  []Pt     `json:"live_pts"`
	PaperN   int64    `json:"paper_n"`
	PFills   int64    `json:"paper_fills"`
	PWins    int64    `json:"paper_wins"`
	PPerH    float64  `json:"paper_per_h"`
	PaperPts []Pt     `json:"paper_pts"`
	Budgets  []Budget `json:"budgets"`
	Recent   []Recent `json:"recent"`
	Stage    *Stage   `json:"stage,omitempty"`
	Stages   []Stage  `json:"stages,omitempty"` // more stage lines (SCH: stage 0's three pass lines, stage 1's stops)
	Notes    []Note   `json:"notes,omitempty"`
	Sch      *SchView `json:"sch,omitempty"` // dip69 SCH's card numbers (sch.go)
	Empty    string   `json:"empty,omitempty"`
	// T2 / RA: the shadow's paper (shadow.go), split by what live did with each trigger
	Shadow    bool    `json:"shadow,omitempty"`
	PaperSize float64 `json:"paper_size,omitempty"`          // the paper's size (SOL)
	LiveSize  float64 `json:"live_size,omitempty"`           // the live fills' mean size (SOL)
	PArmedWin int64   `json:"paper_armed_windows,omitempty"` // paper windows on a trigger live armed
	PArmedN   int64   `json:"paper_armed_fills,omitempty"`
	PArmed    float64 `json:"paper_armed,omitempty"`       // their paper (SOL)
	PMatch    int64   `json:"paper_live_filled,omitempty"` // paper fills whose trigger live filled too
	Ratio     float64 `json:"live_paper_ratio,omitempty"`  // live ÷ the armed windows' paper at the live size
	HasRatio  bool    `json:"has_ratio,omitempty"`
	PaperNote string  `json:"paper_note,omitempty"` // why the paper is missing (RA without its observatory file)
	// dip70: the engine's new paper of this arm (paper_status / its windows; nil = none: paper70.go)
	P70 *P70View `json:"paper70,omitempty"`
	// dip100 SELLER's card (its paper is its own records': statearms.go)
	Seller *SellerView `json:"seller,omitempty"`
	// MARKHOR POOLS / CURVE, SELLER2, SWEEP: the card of their own notes; the LIVE card's own lines (markhor.go)
	Own      *OwnCard     `json:"own,omitempty"`
	LiveMore []DetailLine `json:"live_more,omitempty"`
	LiveFoot string       `json:"live_foot,omitempty"`
}

var armLines = map[string]string{
	"t2": "buys the dip right after a 6%+ whale dumps", "rearm": "re-arms on a token after a big holder's dump and buys the next dip",
	"gd": "buys the PumpSwap pool behind the fleet's graduation sell", "hm1": "buys when the holder model expects a big holder to sell",
	"mh1": "Mayhem: buys behind a big agent sell on Mayhem tokens", "lr1": "launch rush: buys early in a launch the model picks",
	"devx": "dev exit: buys behind a listed dev's full sell", "split": "buys behind a holder's split sell",
	"bt1": "busy token: buys dips on heavily traded tokens", "bt2": "busy token (looser holder rule): buys dips on heavily traded tokens",
	"predl7": "pre-dump: buys ahead of a listed wallet's expected dump", "pd7v4": "pre-dump v4: the value-list variant of PD7",
	"pd7v6": "pre-dump v6: the stricter value-list variant of PD7", "wf1": "wallet follow: copies listed wallets' buys",
	"pf2": "payer first: buys a new token's first dump by a known payer (PF1's engine path; PF2 = its lean send profile)",
	"mc1": "copies MCMC5fP2's dump-rebound trades", "crowdexit": "the crowd-exit verdict on our fills", "mh3": "FRA: one cheap copy after another wallet's Mayhem dump",
	"sch":  "buys inside a ledger wallet's scheduled dump window (its clock)",
	"gdp":  "GRAD-DUMP pre-sent: limit tries on the new pool from its first trade, before the fleet's sell (paper only)",
	"reg":  "the regular (M2) buy: picks a dump it has seen and buys right after it (paper unless the regular key is live)",
	"lc":   "LEADCOPY: pre-sent tries behind a precursor's buy, filled only while a leader holds (the guard)",
	"both": "buys a big holder's dump where our model and the good rivals' tries agree", "sl1": "buys right behind a big holder's sale that two models see coming",
	"rec1": "buys where rivals with a good recent record are trying", "mc3": "copies MCMC5fP2's dump-rebound trades (the retrained model)",
	poolKey: "tries to buy in a PumpSwap pool right behind the sale of a holder its model expects to sell; sold after 2 slots without a buyer, 25 at most",
	"mk2":   "the same on the bonding curve: tries behind a holder's expected sale",
	"sl2":   "SELLER's idea with a second model: buys right behind a holder's expected sale",
	"sl3":   "SELLER's idea with a third model: tries right behind the sale of a holder it expects to sell",
	"sw1":   "buys behind the expected sale of a wallet that sells often",
	"bn1":   "buys the next dump of a holder whose earlier dumps bounced", "sr1": "the model of BOTH alone, over more windows (log only)",
}

// paperRule: how an arm's paper SOL is made (one muted line).
func paperRule(k string) string {
	switch k {
	case "mh1":
		return "paper = row 10 pnl x0.8 minus 6 tries a slot at 10,500"
	case "bt1", "bt2":
		return "paper = row 20 at 0.35 SOL, net of the tries (chart: gross per window)"
	case "wf1":
		return "paper = row 15 at 0.35 SOL, net of the tries"
	case "lr1":
		return "paper = the S30 calibrated value per paper trade"
	case "gd":
		return "paper = row s30 at the arm's size, +100 slots"
	case "pf1", "pf2":
		return "paper = row 10, followers x0.8"
	case "sch":
		return "paper = the engine's would-windows: T2's exit after the tip + 2 tx and the failed tries"
	case "reg":
		return "paper = the engine's regular paper tracker: net of its costs, no-fill 0.5 mSOL, at the start's size"
	case "sl1":
		return "paper = its own records, after the failed tries' fees"
	case poolKey, "mk2", "sl2", "sw1":
		return ownRule[k]
	case "both", "sr1", "rec1", "mc3", "bn1", "sl3":
		return "paper = the engine's paper status"
	}
	return "paper = row 10, followers x0.8, minus the would-send tries"
}

// armViews: the ARMS tab's arms (the board's rows; live first, then by paper SOL).
func (b *Board) armViews(v *core.View, A *Acc, X Extras) {
	hours := b.Up / 3600
	byArm := map[string][]TradeRow{}
	for _, t := range b.Trades {
		byArm[t.Arm] = append(byArm[t.Arm], t)
	}
	arms := b.Arms[:len(b.Arms):len(b.Arms)]
	if r := b.regRow(v, A); r != nil { // the regular buys: ARMS only (regular.go)
		arms = append(arms, *r)
	}
	arms = append(arms, b.stOnly(A)...) // RECON, MC3, BOUNCER, an arm that is off: ARMS only, from the start of the run (statearms.go)
	for _, a := range arms {
		av := ArmView{ArmRow: a, Line: armLines[a.Key]}
		av.Held = strings.HasPrefix(a.Status, "stopped") || strings.HasPrefix(a.Status, "back to") || strings.HasPrefix(a.Status, "HELD")
		// live: the arm's closed positions in time
		trs := byArm[a.Key]
		sort.SliceStable(trs, func(i, j int) bool { return trs[i].T < trs[j].T })
		cum := 0.0
		var sw, sl float64
		for _, t := range trs {
			if !t.HasPnl {
				continue
			}
			av.LiveN++
			p := float64(t.Pnl) / lamF
			cum += p
			av.LivePts = append(av.LivePts, Pt{t.T, cum})
			if t.Pnl > 0 {
				av.LiveW++
				sw += p
			} else {
				av.LiveL++
				sl += p
			}
			if av.Since == 0 || t.T < av.Since {
				av.Since = t.T
			}
		}
		if av.LiveW > 0 {
			av.AvgWin = sw / float64(av.LiveW)
		}
		if av.LiveL > 0 {
			av.AvgLoss = sl / float64(av.LiveL)
		}
		if a.HasLive && hours > 0.05 {
			av.PerH = float64(a.Live) / lamF / hours
		}
		for i := len(trs) - 1; i >= 0 && len(av.Recent) < 8; i-- {
			t := trs[i]
			av.Recent = append(av.Recent, Recent{T: t.T, Mint: t.Mint, Sol: float64(t.Pnl) / lamF, Pct: t.Pct, Has: t.HasPnl, Why: t.Why, Live: true,
				Paper: t.PaperE, HasPaper: t.HasPaperE})
		}
		// paper: the arm's own records
		if p := A.Paper[a.Key]; p != nil {
			av.PaperN, av.PFills, av.PWins = p.N, p.Fills, p.Wins
			av.PaperPts = append([]Pt(nil), p.Pts...)
			if av.Since == 0 || (p.First > 0 && p.First < av.Since) {
				av.Since = p.First
			}
			if len(av.Recent) == 0 {
				for i := len(p.Last) - 1; i >= 0; i-- {
					r := p.Last[i]
					why := r.Why
					if !r.Fill {
						if why == "" {
							why = "no fill"
						} else {
							why = "no fill · " + strings.ReplaceAll(why, "_", " ")
						}
					} else if why != "" {
						why = strings.ReplaceAll(why, "_", " ")
					}
					av.Recent = append(av.Recent, Recent{T: r.T, Mint: r.Mint, Sol: r.Pnl, Why: why})
				}
			}
		}
		if a.HasPaper && hours > 0.05 {
			av.PPerH = a.Paper / hours
		}
		if a.HasPaper || av.PaperN > 0 {
			av.PaperWhy = paperRule(a.Key)
		}
		if a.Key == "t2" || a.Key == "rearm" {
			av.shadow(a.Key, trs, v, A, X, hours)
		}
		av.Setup = armSetup(a.Key, v)
		if a.Key == "reg" {
			av.PaperN = A.Reg.Picks // its card: picks (the paper records are its exits and no-fills)
			av.Setup = regSetup(v, A)
		}
		if len(trs) > 0 && trs[len(trs)-1].Spend > 0 && (a.Key == "t2" || a.Key == "rearm") { // the size it trades at now (the control file's)
			sz := core.F(float64(trs[len(trs)-1].Spend)/lamF, 2) + " ◎"
			if i := strings.Index(av.Setup, " ◎"); i >= 0 {
				av.Setup = sz + av.Setup[i+len(" ◎"):]
			} else {
				av.Setup = sz + " · " + av.Setup
			}
		}
		av.Budgets = armBudgets(a.Key, v, b, A)
		if a.Key == "reg" {
			av.Budgets = regBudgets(v)
		}
		av.Stage = armStage(a.Key, v)
		av.P70 = b.p70View(a.Key, A, a.Mode == "LIVE" || a.Mode == "PROBE")
		if av.LiveN == 0 && av.PaperN == 0 && !a.HasPaper && !a.HasLive && av.P70 == nil {
			av.Empty = "no records yet: it starts logging after the next restart with its key on"
		}
		if a.Key == "sch" && A.Sch != nil { // dip69: its own cards, limits, stage lines, ledger
			av.sch(A, b, v, hours)
			if p := A.Paper["sch"]; p != nil && p.First > 0 && (av.Since == 0 || p.First < av.Since) {
				av.Since = p.First
			}
			if t0 := A.Sch.Run.T0; t0 > 0 && (av.Since == 0 || t0 < av.Since) {
				av.Since = t0
			}
		}
		b.stView(&av, A)
		if av.Since == 0 {
			av.Since = int64(b.NowNS - b.Up*1e9)
		}
		b.ArmViews = append(b.ArmViews, av)
	}
	if A.P70 != nil { // dip70: an arm with new paper and no row yet gets one from the common shape alone
		have := map[string]bool{}
		for _, av := range b.ArmViews {
			have[av.Key] = true
		}
		if A.hasBoth() { // SEER's own paper: a line on BOTH's card, no row next to it
			have["sr1"] = true
		}
		b.ArmViews = append(b.ArmViews, b.p70Rows(A, have)...)
	}
	if X.FRA != nil && X.FRA.MH3 != nil { // MH3 on the FRA engine (--fra-file)
		m := X.FRA.MH3
		av := ArmView{ArmRow: ArmRow{Key: "mh3", Name: "MH3", Desc: "FRA", Type: ArmType("mh3"), Mode: normMode(fmt.Sprint(m["mode"]))}, Line: armLines["mh3"]}
		would := jf(m, "would")
		av.Would, av.HasWould, av.Count = int64(would), true, fmt.Sprintf("%.0f would", would)
		if n, ok := jnum(jget(m, "wallet_run_net")); ok {
			av.Live, av.HasLive = int64(n), true
		}
		t := jf(m, "t")
		if X.FRA.MH3T0 > 0 && t > float64(X.FRA.MH3T0) {
			h := (t - float64(X.FRA.MH3T0)) / 3600e9
			if h > 0 {
				r := would / h
				av.Stage = &Stage{Text: fmt.Sprintf("would-fires %.0f / h (band 24 .. 44)", r), Value: r, Target: 24, Pass: r >= 24 && r <= 44}
			}
			av.Since = X.FRA.MH3T0
		}
		b.ArmViews = append(b.ArmViews, av)
	}
	for i := range b.ArmViews { // every row's type from the one map ("?" = a kind this monitor does not know)
		b.ArmViews[i].Type = ArmType(b.ArmViews[i].Key)
	}
	sort.SliceStable(b.ArmViews, func(i, j int) bool {
		a, c := b.ArmViews[i], b.ArmViews[j]
		la, lc := a.Mode == "LIVE" || a.Mode == "PROBE", c.Mode == "LIVE" || c.Mode == "PROBE"
		if !la && !lc && (a.Key == poolKey && a.HasLive) != (c.Key == poolKey && c.HasLive) { // MARKHOR POOLS back in log: its real money stays right under the live arms
			return a.Key == poolKey && a.HasLive
		}
		if la != lc {
			return la
		}
		if la {
			if (a.Key == "t2") != (c.Key == "t2") {
				return a.Key == "t2"
			}
			if (a.Key == "rearm") != (c.Key == "rearm") {
				return a.Key == "rearm"
			}
			return a.Live > c.Live
		}
		if b.P70 != nil { // a run with the new paper: by it
			if less, ok := p70Less(a, c); ok {
				return less
			}
			return false
		}
		if a.HasPaper != c.HasPaper {
			return a.HasPaper
		}
		return a.Paper > c.Paper
	})
}

// shadow: T2's / RA's paper from their shadow windows (row c), the armed-live split, the live fills it matched and live ÷ paper.
func (av *ArmView) shadow(k string, trs []TradeRow, v *core.View, A *Acc, X Extras, hours float64) {
	var sum float64
	var n int
	for _, t := range trs {
		if t.HasPnl && t.Spend > 0 {
			sum += float64(t.Spend) / lamF
			n++
		}
	}
	live := 0.0
	if n > 0 {
		live = sum / float64(n)
	} else if k == "rearm" && v.RA.Cfg.Spend > 0 {
		live = float64(v.RA.Cfg.Spend) / lamF
	} else if s, ok := v.PSCfg["spend"].(core.Num); ok && s.Ok() {
		live = s.Float() / lamF
	}
	ps, size, rule, note := shadowPapers(k, A, X, live)
	av.PaperNote = note
	if ps == nil {
		return
	}
	av.Shadow, av.PaperSize, av.LiveSize = true, size, live
	av.PaperN, av.PFills, av.PWins = 0, 0, 0
	cum := 0.0
	pts := make([]Pt, 0, len(ps))
	for _, p := range ps {
		av.PaperN++
		cum += p.v
		pts = append(pts, Pt{p.t, cum})
		if p.fill {
			av.PFills++
			if p.v > 0 {
				av.PWins++
			}
		}
		if p.armed {
			av.PArmedWin++
			av.PArmed += p.v
			if p.fill {
				av.PArmedN++
				if p.liveFill {
					av.PMatch++
				}
			}
		}
		if p.t > 0 && (av.Since == 0 || p.t < av.Since) {
			av.Since = p.t
		}
	}
	for len(pts) > 2000 { // every other point (the last stays exact)
		k := 0
		last := pts[len(pts)-1]
		for i := 0; i < len(pts); i += 2 {
			pts[k] = pts[i]
			k++
		}
		pts = pts[:k]
		if pts[len(pts)-1] != last {
			pts = append(pts, last)
		}
	}
	av.PaperPts = pts
	av.Paper, av.HasPaper, av.PaperWhy = cum, true, rule
	if hours > 0.05 {
		av.PPerH = cum / hours
	}
	scale := 1.0
	if size > 0 && live > 0 {
		scale = live / size
	}
	if d := av.PArmed * scale; d > 0 && av.HasLive {
		av.Ratio, av.HasRatio = float64(av.Live)/lamF/d, true
	}
	if len(av.Recent) == 0 {
		for i := len(ps) - 1; i >= 0 && len(av.Recent) < 8; i-- {
			if p := ps[i]; p.fill {
				av.Recent = append(av.Recent, Recent{T: p.t, Mint: p.mint, Sol: p.v, Why: "paper row c"})
			}
		}
	}
}

// armSetup: size / tries a slot / exit in one short line.
func armSetup(k string, v *core.View) string {
	num := func(key string) (core.Num, bool) {
		n, ok := v.PSCfg[key].(core.Num)
		return n, ok && n.Ok()
	}
	switch k {
	case "t2":
		var parts []string
		if n, ok := num("spend"); ok {
			parts = append(parts, core.F(n.Float()/lamF, 2)+" ◎")
		}
		if n, ok := num("k"); ok {
			parts = append(parts, n.Repr()+" tries/slot")
		}
		if n, ok := num("exit_slots"); ok {
			parts = append(parts, "exit after "+n.Repr()+" slots")
		}
		return strings.Join(parts, " · ")
	case "rearm":
		if c := v.RA.Cfg; c.On {
			s := core.F(float64(c.Spend)/lamF, 2) + " ◎ · window dump+" + fmt.Sprint(c.Wait) + " → +" + fmt.Sprint(c.Wait+c.Gap) + " slots"
			if c.Quiet != "" {
				s += " · QUIET " + c.Quiet
			}
			return s
		}
	}
	for _, key := range []string{"paper_" + k, "pf1", "d67"} {
		s := sec(v, key)
		if s == nil || (key == "pf1" && k != "pf1" && k != "pf2") || (key == "d67" && k != "gd") {
			continue
		}
		if sz := jf(s, "size"); sz > 0 {
			out := core.F(sz/lamF, 3) + " ◎ paper size"
			if k == "pf2" {
				if p := pfProfile(v); p != "" {
					out += " · " + p
				}
			}
			return out
		}
	}
	if k == "pf2" {
		return pfProfile(v)
	}
	if k == "mh1" {
		if s := sec(v, "mh1_live"); s != nil {
			return jstr(s, "size") + " ◎ · " + jstr(s, "k") + " tries/slot"
		}
	}
	return ""
}

// pfProfile: PF2's send profile now ("send pf1e20", "send base"; "" = no SEND PROFILES block): the pf1 entry of the send
// assignments (v1's send63 block: the status line's "arms ..." part, else the control file's send_pf1 / send_pf1_ab).
func pfProfile(v *core.View) string {
	s := sec(v, "send63")
	if s == nil {
		return ""
	}
	return pfAssign(jstr(s, "assign"))
}

// pfAssign: the pf1 entry of a send assignments text ("send pf1e20"; "send base" when pf1 is not in it).
func pfAssign(as string) string {
	depth, from := 0, 0
	var parts []string
	for i := 0; i < len(as); i++ { // "pf1 pf1e20, t2 lean12" / "pf1 A/B [pf1_base, lean12], ...": split on ", " outside brackets
		switch as[i] {
		case '[':
			depth++
		case ']':
			depth--
		case ',':
			if depth == 0 {
				parts = append(parts, strings.TrimSpace(as[from:i]))
				from = i + 1
			}
		}
	}
	parts = append(parts, strings.TrimSpace(as[from:]))
	for _, p := range parts {
		if strings.HasPrefix(p, "pf1 ") {
			return "send " + strings.TrimSpace(strings.TrimPrefix(p, "pf1 "))
		}
	}
	return "send base"
}

// armBudgets: the arm's limits (used of cap).
func armBudgets(k string, v *core.View, b *Board, A *Acc) []Budget {
	var out []Budget
	switch k {
	case "t2", "rearm":
		if fb, ok := v.PSCfg["fee_budget"].(core.Num); ok && fb.Truthy() && k == "t2" {
			out = append(out, Budget{"fees (pre-send)", float64(v.PS.Fees) / lamF, fb.Float() / lamF, "◎"})
		}
		if d := v.D24; d != nil && d.Bud24 > 0 && k == "t2" {
			out = append(out, Budget{"fees 24 h", float64(d.Fee24) / lamF, float64(d.Bud24) / lamF, "◎"})
		}
		if b.HasKill && k == "t2" {
			cap := killOf(v, A)
			if cap > 0 {
				loss := float64(max(0, -b.NET)) / lamF
				out = append(out, Budget{"run loss (kill switch)", loss, float64(cap) / lamF, "◎"})
			}
		}
	case "pf1", "pf2":
		if s := sec(v, "pf1"); s != nil {
			if l := jlist(s, "budget_fills"); len(l) == 2 {
				a, _ := jnum(l[0])
				c, _ := jnum(l[1])
				out = append(out, Budget{"fills", a, c, ""})
			}
			if l := jlist(s, "budget_fees"); len(l) == 2 {
				a, _ := jnum(l[0])
				c, _ := jnum(l[1])
				out = append(out, Budget{"fees", a / lamF, c / lamF, "◎"})
			}
			if c := jf(s, "loss_cap_lamports"); c > 0 {
				out = append(out, Budget{"loss", max(0, -jf(s, "realized_lamports")) / lamF, c / lamF, "◎"})
			}
		}
	case "mh1":
		if s := sec(v, "mh1_live"); s != nil && normMode(jstr(s, "mode")) == "LIVE" {
			if c := jf(s, "max_fills"); c > 0 {
				out = append(out, Budget{"fills", jf(s, "fills"), c, ""})
			}
			if c := jf(s, "fee_budget"); c > 0 {
				out = append(out, Budget{"fees", jf(s, "fees") / lamF, c, "◎"})
			}
			if c := jf(s, "loss_cap"); c > 0 {
				out = append(out, Budget{"loss", max(0, -jf(s, "realized")) / lamF, c, "◎"})
			}
		}
	}
	return out
}

// armStage: a staged test's progress toward its pass line.
func armStage(k string, v *core.View) *Stage {
	switch k {
	case "gd":
		if s := sec(v, "d67"); s != nil {
			pd := jf(s, "per_day")
			return &Stage{Text: fmt.Sprintf("stage 0: %.0f events / day (pass >= 20)", pd), Value: pd, Target: 20, Pass: pd >= 20}
		}
	case "pf1", "pf2":
		if s := sec(v, "pf1"); s != nil && jget(s, "le10_pct") != nil {
			p := jf(s, "le10_pct")
			return &Stage{Text: fmt.Sprintf("fills within 10 tx: %.0f%% (pass >= 25%%)", p), Value: p, Target: 25, Pass: p >= 25}
		}
	}
	return nil
}
