package mon2

// THE ARMS THAT KEEP THEIR OWN NOTES (dip111 SELLER2, dip112 SWEEP, dip115 MARKHOR 2 on the curve and in the pools) and MARKHOR POOLS'
// own money.
//
// Each writes a status a minute with what it would have made so far ("MODELLED": drawn from the landing places of our real buys):
//
//	mk2p  MARKHOR POOLS  mk2_status with "part":"pools": money.pools.half_sol (0.5 SOL a buy, one name a try), a sale known for 60 %
//	mk2   MARKHOR CURVE  mk2_status without a part: money.curve.all_tries_leave, known for 60 %
//	sl2   SELLER2        sl2_status.paper, its main set, all picks
//	sw1   SWEEP          sw1_status.paper
//
// The number shown is the NORMAL one, the cautious one stands on the card. A live arm's paper is its LIVE PERIOD's: the change of that number
// from one status to the next while the status before said live (for the pools: live with a real size, not the route test).
//
// MARKHOR POOLS trades real money, and the engine books it apart: its positions are mk2_position records, not presend_live_realized, so NET
// (dipmon v1's RUN P&L, the engine's count) does not hold them. Its result here = the engine's own running number "run_net" (every mk2_land
// and mk2_position carries it): the positions' results minus the fees of the tries outside a position. (The sum of the positions minus the sum
// of ALL failed tries' fees is a hair lower: the fee of a try that fails behind a fill is already in that position's costs.) The money is in
// the same wallet, and the engine's kill switch and profit lock read the WALLET (dipmode.rs: balance + open - start), so their distances count
// it (core.Ctx.SideNet).

import (
	"encoding/json"
	"fmt"
	"math"
	"sort"
	"strings"

	"dipmon/internal/core"
)

const (
	poolKey   = "mk2p"
	realSize  = 0.01 // SOL: a buy under this is the route test of 30 Dec, not trading
	poolAsk   = "half_sol"
	poolKnown = 0.6
)

// OwnNums: an arm's own running numbers (SOL).
type OwnNums struct {
	Net, Cautious, Buys, Won, Tried, Fees float64
	HasC, HasWon, HasTried, HasFees       bool
}

func (a OwnNums) plus(b OwnNums, sign float64) OwnNums {
	return OwnNums{a.Net + sign*b.Net, a.Cautious + sign*b.Cautious, a.Buys + sign*b.Buys, a.Won + sign*b.Won, a.Tried + sign*b.Tried, a.Fees + sign*b.Fees,
		a.HasC || b.HasC, a.HasWon || b.HasWon, a.HasTried || b.HasTried, a.HasFees || b.HasFees}
}

// OwnAcc: one arm's own notes over the journal.
type OwnAcc struct {
	Sess      int
	Base, Cur OwnNums // the earlier sessions' last numbers, this session's
	Has       bool
	First     int64
	Pts       []Pt
	NotReady  bool // the newest status: its model / files are not in
	Picks     int64
	Model     string
	// the live period
	Live           OwnNums
	WasLive        bool // the newest status said live (with a real size)
	EverLive       bool
	LiveT0, LiveT1 int64
	LivePts        []Pt
	Log            bool // some status with numbers said log
}

func (O *OwnAcc) nums() OwnNums { return O.Base.plus(O.Cur, 1) }

func (A *Acc) own(k string) *OwnAcc {
	S := A.st()
	if S.Own == nil {
		S.Own = map[string]*OwnAcc{}
	}
	o := S.Own[k]
	if o == nil {
		o = &OwnAcc{Sess: A.Sess}
		S.Own[k] = o
	}
	if o.Sess != A.Sess { // a restart: the arm counts from 0 again, the run goes on
		o.Base, o.Cur, o.WasLive, o.Sess = o.nums(), OwnNums{}, false, A.Sess
	}
	return o
}

func (A *Acc) ownOf(k string) *OwnAcc {
	if A.St == nil {
		return nil
	}
	return A.St.Own[k]
}

func (O *OwnAcc) add(t int64, n OwnNums, live bool) {
	d := n.plus(O.Cur, -1)
	O.Cur = n
	O.Has = true
	if O.First == 0 {
		O.First = t
	}
	if v := O.nums().Net; len(O.Pts) == 0 || O.Pts[len(O.Pts)-1].V != v {
		O.Pts = thin(append(O.Pts, Pt{t, v}))
	}
	if O.WasLive {
		O.Live = O.Live.plus(d, 1)
		O.LiveT1 = t
		if v := O.Live.Net; len(O.LivePts) == 0 || O.LivePts[len(O.LivePts)-1].V != v {
			O.LivePts = thin(append(O.LivePts, Pt{t, v}))
		}
	}
	if live && !O.EverLive {
		O.EverLive, O.LiveT0, O.LiveT1 = true, t, t
		O.LivePts = append(O.LivePts, Pt{t, 0})
	}
	O.WasLive = live
	O.Log = O.Log || !live
}

// PoolPos: one MARKHOR POOLS position.
type PoolPos struct {
	Sess      int
	N, Pick   int64
	T, TSold  int64 // the fill's record, the result's
	Mint      string
	Pool      string
	Slot, Idx int64
	SoldSlot  int64
	SoldIdx   int64
	In, Out   int64
	Costs     int64
	Net       int64
	Held      int64
	Exit      string
	Tokens    int64
	Est       bool // the SOL out is an estimate (the sale was not seen)
	Done      bool
}

// PoolAcc: MARKHOR POOLS' real money.
type PoolAcc struct {
	Sess      int
	Base, Cur int64 // the engine's run_net: the earlier sessions' last, this session's
	Pos       []PoolPos
	Tries     int64 // landed tries (won or failed)
	Failed    int64
	Fees      int64           // the failed tries' fees, all of them
	Mins      map[int64]int64 // minute -> the change of the result
	Pts       []Pt
	Size      float64 // the size in force (SOL)
	RealT0    int64   // the first status that is live with a real size
	TestNet   int64   // the result before it (the route test)
	Dead      string  // its live thread died: what it held
}

func (P *PoolAcc) net() int64 { return P.Base + P.Cur }

func (A *Acc) pool() *PoolAcc {
	S := A.st()
	if S.Pool == nil {
		S.Pool = &PoolAcc{Sess: A.Sess, Mins: map[int64]int64{}}
	}
	if p := S.Pool; p.Sess != A.Sess {
		p.Base, p.Cur, p.Sess = p.net(), 0, A.Sess
	}
	return S.Pool
}

func (A *Acc) poolOf() *PoolAcc {
	if A == nil || A.St == nil {
		return nil
	}
	return A.St.Pool
}

// has: real money moved.
func (P *PoolAcc) has() bool { return P != nil && (len(P.Pos) > 0 || P.Tries > 0 || P.net() != 0) }

// PoolNet: the pools' result over the run (ok = there is one), and this session's part.
func (A *Acc) PoolNet() (run, sess int64, ok bool) {
	P := A.poolOf()
	if !P.has() {
		return 0, 0, false
	}
	if P.Sess == A.Sess {
		sess = P.Cur
	}
	return P.net(), sess, true
}

// SideNet: this session's money in the wallet that NET does not hold (core.Ctx.SideNet).
func (A *Acc) SideNet() int64 { _, s, _ := A.PoolNet(); return s }

func (P *PoolAcc) to(t, runNet int64) {
	if d := runNet - P.Cur; d != 0 {
		P.Cur = runNet
		P.Mins[t/60e9] += d
		P.Pts = thin(append(P.Pts, Pt{t, float64(P.net()) / lamF}))
	}
}

// ---------------------------------------------------------------------------------------------------------------- the records

func (A *Acc) ownFeed(e string, line []byte) bool {
	switch e {
	case "mk2_status", "sl2_status", "sw1_status":
		var m map[string]json.RawMessage
		if json.Unmarshal(line, &m) != nil {
			return true
		}
		A.seeT(tInt(m))
		switch {
		case e == "sl2_status":
			A.ownStatus("sl2", m)
		case e == "sw1_status":
			A.ownStatus("sw1", m)
		case rawS(m, "part") == "pools":
			A.ownStatus(poolKey, m)
		default:
			A.ownStatus("mk2", m)
		}
	case "mk2_land":
		var o struct {
			T      int64  `json:"t"`
			Part   string `json:"part"`
			Kind   string `json:"kind"`
			Res    string `json:"res"`
			Fee    int64  `json:"fee"`
			RunNet *int64 `json:"run_net"`
		}
		if json.Unmarshal(line, &o) != nil || o.Part != "pools" {
			return true
		}
		A.seeT(o.T)
		P := A.pool()
		if o.Kind == "buy" {
			P.Tries++
			if o.Res != "ok" {
				P.Failed++
				P.Fees += o.Fee
			}
		}
		if o.RunNet != nil {
			P.to(o.T, *o.RunNet)
		}
	case "mk2_fill":
		var o struct {
			T, N, Pick, Slot, Idx, Tokens int64
			Part, Mint, Pool              string
			SolIn                         int64 `json:"sol_in"`
		}
		if json.Unmarshal(line, &o) != nil || o.Part != "pools" {
			return true
		}
		A.seeT(o.T)
		P := A.pool()
		if q := P.find(A.Sess, o.N, o.Mint); q != nil { // a second try of the pick filled too
			q.In += o.SolIn
			q.Tokens += o.Tokens
			return true
		}
		P.Pos = append(P.Pos, PoolPos{Sess: A.Sess, N: o.N, Pick: o.Pick, T: o.T, Mint: o.Mint, Pool: o.Pool, Slot: o.Slot, Idx: o.Idx, In: o.SolIn, Tokens: o.Tokens})
	case "mk2_position":
		var o struct {
			T, N, Pick, Held, Costs, Net, Tokens int64
			Part, Mint, Pool                     string
			Exit                                 string
			FillSlot                             int64  `json:"fill_slot"`
			FillIdx                              int64  `json:"fill_idx"`
			SoldSlot                             int64  `json:"sold_slot"`
			SoldIdx                              int64  `json:"sold_idx"`
			SolIn                                int64  `json:"sol_in"`
			SolOut                               int64  `json:"sol_out"`
			Est                                  bool   `json:"out_estimated"`
			RunNet                               *int64 `json:"run_net"`
		}
		if json.Unmarshal(line, &o) != nil || o.Part != "pools" {
			return true
		}
		A.seeT(o.T)
		P := A.pool()
		q := P.find(A.Sess, o.N, o.Mint)
		if q == nil {
			P.Pos = append(P.Pos, PoolPos{Sess: A.Sess, N: o.N, T: o.T})
			q = &P.Pos[len(P.Pos)-1]
		}
		q.Pick, q.Mint, q.Pool, q.Slot, q.Idx, q.SoldSlot, q.SoldIdx = o.Pick, o.Mint, o.Pool, o.FillSlot, o.FillIdx, o.SoldSlot, o.SoldIdx
		q.In, q.Out, q.Costs, q.Net, q.Held, q.Exit, q.Est, q.Done, q.TSold = o.SolIn, o.SolOut, o.Costs, o.Net, o.Held, o.Exit, o.Est, true, o.T
		if o.Tokens > 0 {
			q.Tokens = o.Tokens
		}
		if o.RunNet != nil {
			P.to(o.T, *o.RunNet)
		}
	case "mk2_limit":
		var o struct {
			T         int64
			Part, Why string
		}
		if json.Unmarshal(line, &o) == nil && o.Part == "pools" {
			A.seeT(o.T)
			a := A.st().arm(poolKey)
			a.Mode, a.Why = "log", budgetWhy(o.Why)
		}
	case "mk2_file":
		var o struct {
			Part, What string
			OK         bool
			Held       []string
		}
		if json.Unmarshal(line, &o) == nil && o.Part == "pools" && !o.OK && strings.Contains(o.What, "died") {
			A.pool().Dead = strings.TrimSpace(o.What + " " + strings.Join(o.Held, "; "))
		}
	case "sl3_live_status":
		A.sl3Live(line)
	case "sl3_budget":
		var o struct{ Why string }
		if json.Unmarshal(line, &o) == nil {
			a := A.st().arm("sl3")
			a.Mode, a.Why = "log", budgetWhy(o.Why)
		}
	default:
		return false
	}
	return true
}

func (P *PoolAcc) find(sess int, n int64, mint string) *PoolPos {
	for i := len(P.Pos) - 1; i >= 0; i-- {
		if q := &P.Pos[i]; q.Sess == sess && q.N == n && !q.Done && (q.Mint == mint || q.Mint == "") {
			return q
		}
	}
	return nil
}

// atKnown: the entry of a line's "at" list with the wanted "known".
func atKnown(line map[string]json.RawMessage, known float64) map[string]json.RawMessage {
	var at []map[string]json.RawMessage
	if json.Unmarshal(line["at"], &at) != nil {
		return nil
	}
	for _, x := range at {
		if k, ok := rawF(x, "known"); ok && math.Abs(k-known) < 1e-6 {
			return x
		}
	}
	return nil
}

func ownNums(m map[string]json.RawMessage, net, cautious, buys string) (OwnNums, bool) {
	var n OwnNums
	var ok bool
	if n.Net, ok = rawF(m, net); !ok {
		return n, false
	}
	n.Cautious, n.HasC = rawF(m, cautious)
	n.Buys, _ = rawF(m, buys)
	n.Won, n.HasWon = rawF(m, "won", "wins")
	n.Tried, n.HasTried = rawF(m, "tried")
	n.Fees, n.HasFees = rawF(m, "fees")
	return n, true
}

func (A *Acc) ownStatus(k string, m map[string]json.RawMessage) {
	t := tInt(m)
	O := A.own(k)
	a := A.st().arm(k)
	mode := strings.ToLower(rawS(m, "mode"))
	live := mode == "live"
	O.NotReady = rawBool(m, "ready") == P70Fail
	var md []json.RawMessage
	if json.Unmarshal(m["model"], &md) == nil && len(md) > 0 {
		var s string
		if json.Unmarshal(md[0], &s) == nil {
			O.Model = s
		}
	}
	var n OwnNums
	ok := false
	switch k {
	case poolKey:
		a.Mode = mode
		if lv := rawObj(m["live"]); lv != nil { // its trading part (there once it was live in this session)
			P := A.pool()
			P.Size, _ = rawF(lv, "size")
			if live = live && P.Size >= realSize; live && P.RealT0 == 0 {
				P.RealT0, P.TestNet = t, P.net()
			}
			a.Size = P.Size
			if c := rawObj(lv["caps"]); c != nil {
				f, _ := rawF(c, "fees")
				r, _ := rawF(c, "realized")
				o, _ := rawF(c, "orphan")
				a.Fills, _ = rawF(c, "fills")
				a.Fees, a.Real = f/lamF, (r-o)/lamF
				a.Day, _ = rawF(c, "buys_24h")
			}
			open, _ := rawF(lv, "open")
			a.Out = open * P.Size
			if why := rawS(lv, "limit"); why != "" && mode != "live" {
				a.Why = budgetWhy(why)
			}
			if mode == "live" {
				a.Why = ""
			}
		} else {
			live = false
		}
		if v := rawObj(rawObj(rawObj(m["money"])["pools"])[poolAsk]); v != nil {
			n, ok = ownNums(atKnown(v, poolKnown), "normal", "cautious", "buys")
		}
		O.Picks = int64(jraw(m["picks"], "picks"))
	case "mk2":
		if a.Mode == "" {
			a.Mode = mode
		}
		if v := rawObj(rawObj(rawObj(m["money"])["curve"])["all_tries_leave"]); v != nil {
			n, ok = ownNums(atKnown(v, poolKnown), "normal", "cautious", "buys")
		}
	case "sl2":
		if a.Mode == "" || live {
			a.Mode = mode
		}
		if p := rawObj(m["paper"]); p != nil {
			main := rawS(p, "main")
			if v := rawObj(rawObj(p[main])["all"]); v != nil {
				n, ok = ownNums(v, "net", "net_cautious", "fills")
			}
		}
	case "sw1":
		if a.Mode == "" || live {
			a.Mode = mode
		}
		if p := rawObj(m["paper"]); p != nil {
			n, ok = ownNums(p, "net", "net_cautious", "buys")
		}
	}
	if ok {
		O.add(t, n, live)
	}
}

func jraw(r json.RawMessage, k string) float64 { x, _ := rawF(rawObj(r), k); return x }

// sl3Live: SELLER 3's trading part, each minute: on, held, the numbers against its limits. (A restart of the engine keeps the limits' numbers.)
func (A *Acc) sl3Live(line []byte) {
	var o struct {
		T      int64
		On     bool
		Held   bool
		Budget string
		Why    string
		Caps   struct {
			Fills    float64
			Fees     float64
			Realized float64
			Orphan   float64
			Day      float64 `json:"buys_24h"`
		}
		Limits struct {
			Day  float64 `json:"buys_day"`
			Fees float64
			Loss float64
			Size float64 `json:"size_cap"`
		}
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	A.seeT(o.T)
	a := A.st().arm("sl3")
	a.Mode = "log"
	if o.On {
		a.Mode = "live"
	}
	a.Why = budgetWhy(o.Budget)
	if !o.On && a.Why == "" && o.Held {
		a.Why = "HELD at log: write log, then live"
		if o.Why != "" {
			a.Why = "HELD at log: " + o.Why
		}
	}
	a.Fills, a.Fees, a.Real, a.Day = o.Caps.Fills, o.Caps.Fees/lamF, (o.Caps.Realized-o.Caps.Orphan)/lamF, o.Caps.Day
	a.Size, a.FeeCap, a.LossCap, a.DayCap = o.Limits.Size, o.Limits.Fees, o.Limits.Loss, o.Limits.Day
}

// stChange: a presend_live_ledger_mode record: a change of these arms' keys, a refusal, a limit that sent one back to log.
func (A *Acc) stChange(line []byte) {
	var m map[string]json.RawMessage
	if json.Unmarshal(line, &m) != nil {
		return
	}
	for _, p := range stParts {
		if p.change == "" {
			continue
		}
		r := m[p.change]
		if len(r) == 0 {
			continue
		}
		ok := rawBool(m, "ok") != P70Fail
		if !ok {
			if rawS(m, "key") == p.modeKey() && rawS(m, "err") != "" {
				w := "asked live, not live: "
				if rawBool(m, "waits") == P70OK {
					w = "waits to go live: "
				}
				A.st().arm(p.key).Why = w + rawS(m, "err")
			}
			continue
		}
		ch := rawObj(r)
		if ch == nil {
			continue
		}
		a := A.st().arm(p.key)
		a.keys(p.key, ch)
		mode := strings.ToLower(rawS(ch, p.modeKey()))
		if mode == "" {
			continue
		}
		a.Mode = mode
		a.Why = ""
		if why := rawS(m, "budget", "why"); why != "" && mode != "live" {
			if i := strings.Index(why, ": "); i > 0 && strings.Contains(why[:i], "_") { // "mk2p_fee_cap: fees of .."
				why = why[:i]
			}
			a.Why = budgetWhy(why)
		}
	}
}

// ---------------------------------------------------------------------------------------------------------------- the board

// OwnCard: the PAPER card of an arm with its own notes.
type OwnCard struct {
	Net      float64      `json:"net"`
	Cautious float64      `json:"cautious"`
	HasC     bool         `json:"has_cautious"`
	Lines    []DetailLine `json:"lines"`
	Foot     string       `json:"foot"`
}

func ownKey(k string) bool { return k == poolKey || k == "mk2" || k == "sl2" || k == "sw1" }

func (A *Acc) ownNow(k string, live bool) (n OwnNums, period, ok bool) {
	O := A.ownOf(k)
	if O == nil || !O.Has {
		return n, false, false
	}
	if O.EverLive && (live || k == poolKey) {
		return O.Live, true, true
	}
	return O.nums(), false, true
}

var ownRule = map[string]string{
	poolKey: "its notes, NORMAL: 0.5 ◎ a buy, one name a try, a sale known for 60 %",
	"mk2":   "its notes, NORMAL: all tries leave, a sale known for 60 %",
	"sl2":   "its notes, NORMAL: every pick, after the failed tries' fees",
	"sw1":   "its notes, NORMAL: after the failed tries' fees",
}

// ownRow: the paper part of a row (true = it has numbers).
func (A *Acc) ownRow(r *ArmRow) bool {
	n, _, ok := A.ownNow(r.Key, r.Mode == "LIVE")
	if !ok {
		return false
	}
	r.Would, r.HasWould = int64(math.Round(n.Buys)), true
	r.Paper, r.HasPaper, r.PaperWhy = n.Net, true, ownRule[r.Key]
	return true
}

// poolRow: MARKHOR POOLS' live money on its row.
func (A *Acc) poolRow(r *ArmRow) {
	P := A.poolOf()
	if !P.has() {
		return
	}
	r.HasLive, r.Live = true, P.net()
	r.Fills, r.Wins = 0, 0
	for _, q := range P.Pos {
		r.Fills++
		if q.Done && q.Net > 0 {
			r.Wins++
		}
	}
	if r.Fills > 0 { // (as v1's kinds: an arm with real fills; stRows / arms() say when it went back to log)
		r.Mode = "LIVE"
	}
}

// ownArm: these arms' view on ARMS: the card, the chart, the paper as the list shows it.
func (b *Board) ownArm(av *ArmView, A *Acc) {
	k := av.Key
	O := A.ownOf(k)
	live := av.Mode == "LIVE" || av.Mode == "PROBE"
	if O != nil && O.NotReady {
		av.Notes = append(av.Notes, Note{Text: "its model or start files are not in: it picks nothing", Warn: true})
	}
	if P := A.poolOf(); k == poolKey && P.has() {
		b.poolCard(av, P)
	}
	n, period, ok := A.ownNow(k, live)
	if !ok {
		if av.Empty != "" && av.Mode != "OFF" {
			av.Empty = "no numbers yet: the first come a minute after the start"
		}
		return
	}
	av.Empty = ""
	av.PFills, av.PWins, av.PaperN = int64(math.Round(n.Buys)), int64(math.Round(n.Won)), int64(n.Tried)
	pts, first := O.Pts, O.First
	if period {
		pts, first = O.LivePts, O.LiveT0
	}
	av.PaperPts = append([]Pt(nil), pts...)
	if h := (b.NowNS - float64(first)) / 3600e9; h > 0.05 {
		av.PPerH = n.Net / h
	}
	if av.LiveN == 0 && !av.HasLive && O.First > 0 {
		av.Since = O.First
	}
	c := &OwnCard{Net: n.Net, Cautious: n.Cautious, HasC: n.HasC, Foot: ownRule[k] + "; never in NET"}
	add := func(l, s string) { c.Lines = append(c.Lines, DetailLine{l, s}) }
	s := fmt.Sprintf("%.0f", n.Buys)
	if n.HasWon {
		s += fmt.Sprintf(" · won %.0f", n.Won)
	}
	add("buys", s)
	if n.HasFees {
		add("failed", fmt.Sprintf("-%.3f ◎ of tries", n.Fees))
	}
	if period {
		add("since", t12s(O.LiveT0))
		if O.Log {
			add("whole", fmtS(O.nums().Net, 3)+" ◎ incl. log")
		}
	} else if h := (b.NowNS - float64(first)) / 3600e9; h > 0.05 {
		add("per day", fmtS(n.Net/h*24, 2)+" ◎")
	}
	av.Own = c
	if b.P70 == nil {
		return
	}
	mode := "log"
	if live {
		mode = "live"
	}
	v := &P70View{P70Arm: P70Arm{Name: av.Name, Kind: k, Mode: mode, Windows: av.PaperN, Would: n.Buys, HasWould: true, Paper: n.Net, HasPaper: true}, Own: true, Pts: av.PaperPts, PerH: av.PPerH}
	if period && O.Log {
		v.LivePer, v.Mixed, v.LiveT0, v.LiveT1, v.Whole, v.HasWhole = true, true, O.LiveT0, O.LiveT1, O.nums().Net, true
	}
	av.P70 = v
}

// poolCard: the LIVE card's own lines (its money is not NET's), its hours, the notes about the route test and what is wrong.
func (b *Board) poolCard(av *ArmView, P *PoolAcc) {
	av.LiveFoot = "its own book: NOT in NET, in \"with pools\""
	fees := P.net()
	for _, q := range P.Pos {
		if q.Done {
			fees -= q.Net
		}
	}
	av.LiveMore = append(av.LiveMore, DetailLine{"failed", fmt.Sprintf("%s ◎ · %d tries", fmtS(float64(fees)/lamF, 4), P.Failed)})
	t0 := P.RealT0
	if t0 > 0 {
		av.Since = t0
		if h := (b.NowNS - float64(t0)) / 3600e9; h > 0.05 {
			av.PerH = float64(P.net()-P.TestNet) / lamF / h
		}
		if P.TestNet != 0 {
			av.Notes = append(av.Notes, Note{Text: fmt.Sprintf("live holds %s ◎ of the route test before (0.001 ◎ a buy)", fmtS(float64(P.TestNet)/lamF, 4))})
		}
	}
	if P.Dead != "" {
		av.Notes = append(av.Notes, Note{Text: P.Dead, Warn: true})
	}
}

// poolTrades: the pools' positions as rows of the TRADES tab (in the list only: NET's counts, the lanes and the market line stay NET's).
func (b *Board) poolTrades(A *Acc) {
	P := A.poolOf()
	if P == nil {
		return
	}
	for i, q := range P.Pos {
		r := TradeRow{ID: -1 - i, T: q.T, Kind: armName(poolKey), Arm: poolKey, Mint: q.Mint, Pnl: q.Net, HasPnl: q.Done, Spend: q.In, Exit: q.Exit, Pool: true, Held: q.Held}
		if q.Done && q.In > 0 {
			r.Pct = float64(q.Net) / float64(q.In) * 100
		}
		add := func(l, s string) { r.Detail = append(r.Detail, DetailLine{l, s}) }
		add("setup", "behind the sale of a known holder in the pool "+short8(q.Pool)+fmt.Sprintf(" (pick of slot %d)", q.Pick))
		add("our buy", fmt.Sprintf("%.4f ◎ · slot %d, place %d", float64(q.In)/lamF, q.Slot, q.Idx))
		switch {
		case !q.Done:
			r.Why = "open"
		case q.Exit == "UNSOLD":
			r.Why, r.Alert = "NOT SOLD: sell it by hand", true
			add("not sold", fmt.Sprintf("%d tokens in pool %s: sell by hand", q.Tokens, q.Pool))
		default:
			r.Why = fmt.Sprintf("%s · held %d slots", poolExit(q.Exit), q.Held)
			est := ""
			if q.Est {
				est = " (estimated: the sale was not seen)"
			}
			add("our sell", fmt.Sprintf("%.4f ◎%s · %d slots later, place %d", float64(q.Out)/lamF, est, q.Held, q.SoldIdx))
		}
		if q.Done {
			add("result", fmt.Sprintf("%s ◎ (%+.1f%%) · exit %s", fmtS(float64(q.Net)/lamF, 4), r.Pct, q.Exit))
			add("fees", fmt.Sprintf("%.4f ◎ in this trade", float64(q.Costs)/lamF))
		}
		add("book", "the pools' own book: not in NET, in \"with pools\"")
		b.Trades = append(b.Trades, r)
	}
	if len(P.Pos) > 0 {
		sort.SliceStable(b.Trades, func(i, j int) bool { return b.Trades[i].T > b.Trades[j].T })
	}
}

func short8(s string) string { return core.Short(s, 8) }

func t12s(t int64) string { return core.T12Date(float64(t), false) }

func poolExit(s string) string {
	switch s {
	case "quiet":
		return "2 slots without a buyer"
	case "cap", "timer", "timer_wall":
		return "its longest hold"
	case "run_end":
		return "the run stopped"
	case "blind":
		return "the stream stood still"
	}
	return strings.ReplaceAll(s, "_", " ")
}

// poolMoney: the sum next to NET, and the peak the profit lock sees (the wallet's).
func (b *Board) poolMoney(A *Acc) {
	n, _, ok := A.PoolNet()
	if !ok {
		return
	}
	b.HasPools, b.Pools, b.WithPools = true, n, b.NET+n
}

// poolPeak: the highest NET + pools of a minute series that starts at minute m0.
func (A *Acc) poolPeak(series []int64, m0 int64) (int64, bool) {
	P := A.poolOf()
	if !P.has() || len(series) == 0 {
		return 0, false
	}
	var acc, best int64
	for m, d := range P.Mins {
		if m < m0 {
			acc += d
		}
	}
	for i, x := range series {
		acc += P.Mins[m0+int64(i)]
		best = max(best, x+acc)
	}
	return best, true
}

// armLimits: NEEDS YOU: SELLER 3 / MARKHOR POOLS close to a limit while live, a position that was not sold, and the room the profit lock and
// the kill switch have for one open pool position (while it is open the engine reads the run by its size too low: nothing adds it back).
func (b *Board) armLimits(A *Acc, add func(sev, s string)) {
	for _, k := range []string{poolKey, "sl3"} {
		a := A.state(k)
		if a == nil || normMode(a.Mode) != "LIVE" {
			continue
		}
		near := func(what string, used, cap float64, unit string) {
			if cap > 0 && used >= 0.9*cap {
				if unit == "" {
					add("warn", fmt.Sprintf("%s close to a limit: %s %.0f of %.0f (then back to log)", armName(k), what, used, cap))
				} else {
					add("warn", fmt.Sprintf("%s close to a limit: %s %.3f of %.3f ◎ (then back to log)", armName(k), what, used, cap))
				}
			}
		}
		near("buys in 24 h", a.Day, a.DayCap, "")
		near("fees", a.Fees, a.FeeCap, "◎")
		near("loss", -a.Real, a.LossCap, "◎")
	}
	if P := A.poolOf(); P != nil {
		for _, q := range P.Pos {
			if q.Exit == "UNSOLD" {
				add("bad", "MARKHOR POOLS "+short8(q.Mint)+" NOT SOLD: sell it by hand")
			}
		}
		if P.Dead != "" {
			add("bad", "MARKHOR POOLS "+P.Dead)
		}
	}
	a := A.state(poolKey)
	if a == nil || normMode(a.Mode) != "LIVE" || a.OutCap <= 0 {
		return
	}
	out := int64(a.OutCap * lamF)
	const room = int64(0.05 * lamF)
	if b.HasLock && !b.LockFire && b.LockDist-out < room {
		add("bad", fmt.Sprintf("PROFIT LOCK: an open pool buy (%.2f ◎) could trip it, the run is only %.3f ◎ above its floor", a.OutCap, float64(b.LockDist)/lamF))
	}
	if b.HasKill && b.KillDist-out < room {
		add("bad", fmt.Sprintf("KILL SWITCH: an open pool buy (%.2f ◎) could trip it, it is only %.3f ◎ away", a.OutCap, float64(b.KillDist)/lamF))
	}
}
