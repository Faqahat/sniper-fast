package mon2

import (
	"bytes"
	"encoding/json"
	"sort"
	"strings"
)

// Acc is v2's own accumulator: what the v2 screens show that dipmon v1 never kept (a fill's setup / landing / holders,
// the trades around our hold from presend_live_tape, the follower flow, the whale ledger of the realized record, LR1,
// the preloads, the run's limits). Every field is exported and plain, so the checkpoint can save it as JSON.
type Acc struct {
	Sess    int // the session (run_start count - 1)
	T0      int64
	KillSw  int64   // run_start limits.kill_switch (lamports; 0 = none)
	LockMin float64 // limits.profit_lock.min_sol
	LockF   float64 // limits.profit_lock.frac
	HasLock bool
	LossCap int64

	Arms  map[string]*ArmInfo   // "sess|w": a live window's trigger (the whale, its share, the dump)
	Fills map[string]*FillInfo  // "sess|w|mint"
	Order []string              // fill keys in order
	Tape  map[string][]TapeRow  // "sess|mint": the trades the engine taped around our positions
	Flow  map[string]*FlowInfo  // "sess|w|mint"
	Real  map[string]*RealInfo  // "sess|w|mint"
	Close map[string]*CloseInfo // "sess|w|mint": our sell's landing

	LR1      LR1Info
	Preloads map[string]*Preload  // name -> status (fpnb, hm1, bt, wf1, pd7, ...)
	Present  map[string]int64     // later arms by their records' prefix (mc1, pf2, crowdexit, mh3): record counts
	Paper    map[string]*PaperAcc // the log arms' paper records over the run (arms.go)
	Sh       Shadow               // the T2 shadow's windows (shadow.go)
	Sch      *SchAcc              // dip69 SCH's own records (sch.go; nil = none)
	P70      *P70Acc              // dip70's paper records (paper70.go; nil = none)
	St       *StAcc               // the arms that report their own state: BOTH, SELLER, MC3, RECON, BOUNCER (statearms.go; nil = none)
	RunT     int64                // the newest run_start's time (the session's start)
	LastT    int64                // the newest record time seen by the parsers above
	MH3      map[string]any       // the newest mh3_status (an FRA journal)
	MH3T0    int64
	Reg      RegAcc // the regular buys' paper records and start mode (regular.go)
	LCMode   string // dip71 LEADCOPY: the newest lc_status's mode
	Lines    int64
}

// ArmInfo: a window's trigger.
type ArmInfo struct {
	Kind     string  `json:",omitempty"`
	Whale    string  `json:",omitempty"`
	Pct      float64 `json:",omitempty"` // the whale's share of the supply (%)
	Sol      float64 `json:",omitempty"` // SOL it dumped
	Drop     float64 `json:",omitempty"` // the dump's price drop (%)
	HasDrop  bool    `json:",omitempty"`
	Creator  string  `json:",omitempty"`
	ArmSlot  int64   `json:",omitempty"`
	TrigSlot int64   `json:",omitempty"`
	Sig      string  `json:",omitempty"` // the trigger: the whale's sell (T2) / the dump (re-arm)
	Mint     string  `json:",omitempty"`
}

// FillInfo: one fill record's facts.
type FillInfo struct {
	Sess, W      int64
	Mint, Sig    string
	Kind         string // "t2" | "rearm" | a later kind
	T            int64
	Slot, Idx    int64
	TxBehind     int64
	HasTxBehind  bool
	SlotsSend    int64 // slots_after_send
	SlotsTrig    int64 // slots_after_trigger
	HasSlotsTrig bool
	Path, Client string
	SolIn, Spend int64
	Holders      []Holder
	Flags        []string // v2 names of the fill's own log verdicts (HOLDFLOOR, FLEETSHIELD, G-A floors, ...)
	CrowdExit    string   `json:",omitempty"`
	FirstInBlock bool
	TrigIdx      int64
	TrigSrc      string
	HasTrig      bool
	BotDepth     int64
	HasBotDepth  bool
}

// Holder: a holder at our fill (ann.holders).
type Holder struct {
	W    string
	Pct  float64
	Risk int64
}

// TapeRow: one taped trade.
type TapeRow struct {
	Slot, Idx int64
	Buy       bool
	Sol       int64
	User      string
}

// FlowInfo: presend_live_flow's totals (SOL) right after the fill.
type FlowInfo struct {
	Buy1, Sell1, Buy2, Sell2 float64
	Closed                   string
}

// RealInfo: the realized record's P&L and the whale ledger (n trades with us, their sum) at that time.
type RealInfo struct {
	Pnl      int64
	WhWallet string
	WhN      int64
	WhSum    float64
	HasWh    bool
	Creator  string
}

// CloseInfo: presend_live_close's sell landing (slot, index in the slot).
type CloseInfo struct {
	SellSlot, SellIdx int64
	Exit              string
}

// LR1Info: the LR1 log arm (lr1_decision / lr1_paper).
type LR1Info struct {
	Decisions, Would int64
	Mode             string
	Papers           int64
	PaperFills       int64
	Cal              float64 // the paper's S30 group "cal" sum (SOL): the row the LR1 study judged on
	Groups           map[string]float64
}

// Preload: a preload's state at the start (ok, its age at the start in minutes).
type Preload struct {
	OK     bool
	AgeMin float64 // minutes from its build to the run start (-1 = unknown)
	Hours  float64 // the hours it covers (0 = unknown)
}

// NewAcc: an empty accumulator.
func NewAcc() *Acc {
	return &Acc{Sess: -1, Arms: map[string]*ArmInfo{}, Fills: map[string]*FillInfo{}, Tape: map[string][]TapeRow{},
		Flow: map[string]*FlowInfo{}, Real: map[string]*RealInfo{}, Close: map[string]*CloseInfo{}, Paper: map[string]*PaperAcc{}, Preloads: map[string]*Preload{}, Present: map[string]int64{},
		LR1: LR1Info{Groups: map[string]float64{}}}
}

func sk(parts ...any) string {
	var b strings.Builder
	for i, p := range parts {
		if i > 0 {
			b.WriteByte('|')
		}
		switch x := p.(type) {
		case string:
			b.WriteString(x)
		case int:
			b.WriteString(itoa(int64(x)))
		case int64:
			b.WriteString(itoa(x))
		}
	}
	return b.String()
}

func itoa(n int64) string {
	if n == 0 {
		return "0"
	}
	neg := n < 0
	if neg {
		n = -n
	}
	var buf [24]byte
	i := len(buf)
	for n > 0 {
		i--
		buf[i] = byte('0' + n%10)
		n /= 10
	}
	if neg {
		i--
		buf[i] = '-'
	}
	return string(buf[i:])
}

var presentPre = []struct{ pre, name string }{
	{"mc1_", "mc1"}, {"presend_live_mc1", "mc1"}, {"pf2_", "pf2"}, {"presend_live_pf2", "pf2"},
	{"crowdexit", "crowdexit"}, {"presend_live_crowdexit", "crowdexit"}, {"mh3_", "mh3"}, {"gd_", "gd"}, {"lr1_", "lr1"},
	{"presend_lc_", "lc"}, {"lc_", "lc"}, // dip71 LEADCOPY (records sniper-dip71 ops/strategies/lc/LC_RECORDS.md)
}

var (
	kCrowd = []byte(`"crowdexit"`)
)

// Feed takes one kept record.
func (A *Acc) Feed(ev, line []byte) {
	A.Lines++
	e := string(ev)
	for _, p := range presentPre {
		if strings.HasPrefix(e, p.pre) {
			A.Present[p.name]++
			break
		}
	}
	if A.stFeed(e, line) || A.p70Feed(e, line) || A.schFeed(e, line) || A.paperFeed(e, line) || A.shadowFeed(e, line) || A.regFeed(e, line) {
		return
	}
	switch e {
	case "run_start":
		A.runStart(line)
	case "presend_live_arm":
		A.arm(line)
	case "presend_live_fill":
		A.fill(line)
	case "presend_live_tape":
		A.tape(line)
	case "presend_live_flow":
		A.flow(line)
	case "presend_live_realized":
		A.realized(line)
	case "presend_live_close":
		A.close(line)
	case "lr1_decision":
		A.lr1Dec(line)
	case "lr1_paper":
		A.lr1Paper(line)
	case "presend_live_fpnb_preload", "presend_live_hm1_preload", "presend_live_bt_preload", "presend_live_wf1_preload", "presend_live_pd7v_list",
		"presend_live_quiet_preload":
		A.preload(e, line)
	case "mh3_status":
		var o map[string]any
		if json.Unmarshal(line, &o) == nil {
			A.MH3 = o
		}
	case "mh3_start":
		var o struct {
			T int64 `json:"t"`
		}
		if json.Unmarshal(line, &o) == nil && A.MH3T0 == 0 {
			A.MH3T0 = o.T
		}
	}
}

func (A *Acc) runStart(line []byte) {
	A.Sess++
	var o struct {
		T       int64  `json:"t"`
		LossCap *int64 `json:"loss_cap"`
		Limits  *struct {
			Kill *int64 `json:"kill_switch"`
			Lock *struct {
				Frac json.Number `json:"frac"`
				Min  json.Number `json:"min_sol"`
			} `json:"profit_lock"`
		} `json:"limits"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	if A.T0 == 0 {
		A.T0 = o.T
	}
	A.RunT = o.T
	if o.LossCap != nil {
		A.LossCap = *o.LossCap
	}
	if l := o.Limits; l != nil {
		if l.Kill != nil {
			A.KillSw = *l.Kill
		}
		if l.Lock != nil {
			f, e1 := l.Lock.Frac.Float64()
			m, e2 := l.Lock.Min.Float64()
			if e1 == nil && e2 == nil {
				A.LockF, A.LockMin, A.HasLock = f, m, true
			}
		}
	}
}

func (A *Acc) arm(line []byte) {
	var o struct {
		W    *int64 `json:"w"`
		Kind string `json:"kind"`
		Mint string `json:"mint"`
		Trig *struct {
			Sig    string   `json:"sig"`
			Mint   string   `json:"mint"`
			Wallet string   `json:"wallet"`
			Pct    *float64 `json:"pct"`
			Sol    *float64 `json:"sol"`
			Vsol   *float64 `json:"vsol"`
			Slot   int64    `json:"slot"`
		} `json:"trig"`
		Dump *struct {
			Sig    string   `json:"sig"`
			Seller string   `json:"seller"`
			Pct    *float64 `json:"pct"`
			Sol    *float64 `json:"sol"`
			Drop   *float64 `json:"drop_pct"`
			Slot   int64    `json:"slot"`
		} `json:"dump"`
		Ann *struct {
			Creator string `json:"creator"`
		} `json:"ann"`
		ArmSlot int64 `json:"arm_slot"`
	}
	if json.Unmarshal(line, &o) != nil || o.W == nil {
		return
	}
	a := &ArmInfo{Kind: o.Kind, ArmSlot: o.ArmSlot, Mint: o.Mint}
	if o.Ann != nil {
		a.Creator = o.Ann.Creator
	}
	if t := o.Trig; t != nil {
		a.Whale, a.TrigSlot, a.Sig = t.Wallet, t.Slot, t.Sig
		if a.Mint == "" {
			a.Mint = t.Mint
		}
		if t.Pct != nil {
			a.Pct = *t.Pct
		}
		if t.Sol != nil {
			a.Sol = *t.Sol / 1e9
			if t.Vsol != nil && *t.Vsol > 0 { // the constant-product price move of the whale's sell
				pre := *t.Vsol + *t.Sol
				r := *t.Vsol / pre
				a.Drop, a.HasDrop = (1-r*r)*100, true
			}
		}
	}
	if d := o.Dump; d != nil {
		if a.Sig == "" {
			a.Sig = d.Sig
		}
		if a.Whale == "" {
			a.Whale, a.TrigSlot = d.Seller, d.Slot
		}
		if d.Pct != nil && a.Pct == 0 {
			a.Pct = *d.Pct
		}
		if d.Sol != nil && a.Sol == 0 {
			a.Sol = *d.Sol / 1e9
		}
		if d.Drop != nil {
			a.Drop, a.HasDrop = *d.Drop, true
		}
	}
	A.Arms[sk(A.Sess, *o.W)] = a
}

func (A *Acc) fill(line []byte) {
	var o struct {
		W        *int64 `json:"w"`
		Mint     string `json:"mint"`
		Sig      string `json:"sig"`
		Kind     string `json:"kind"`
		T        int64  `json:"t"`
		Slot     int64  `json:"slot"`
		Idx      int64  `json:"idx"`
		TxBehind *int64 `json:"tx_behind"`
		SAS      int64  `json:"slots_after_send"`
		SAT      *int64 `json:"slots_after_trigger"`
		Path     string `json:"path"`
		Client   string `json:"client"`
		SolIn    int64  `json:"sol_in"`
		Spend    int64  `json:"spend"`
		Trig     *struct {
			Idx  int64  `json:"idx"`
			Slot int64  `json:"slot"`
			Src  string `json:"src"`
		} `json:"trig"`
		Ann *struct {
			Holders []struct {
				W    string  `json:"w"`
				Pct  float64 `json:"pct"`
				Risk int64   `json:"risk"`
			} `json:"holders"`
			Ctx85    bool `json:"ctx85"`
			GrpBlock bool `json:"grp_block"`
			StBlock  bool `json:"st_block"`
			Guard    *struct {
				Block bool `json:"block"`
			} `json:"guard"`
		} `json:"ann"`
		Cascade *struct {
			GA *struct {
				Abort bool `json:"abort"`
			} `json:"ga"`
			GD *struct {
				Abort bool `json:"abort"`
			} `json:"gd"`
		} `json:"cascade"`
		SmallFloor *struct {
			Would bool `json:"would_abort"`
		} `json:"small_floor"`
		Fleetra *struct {
			Would bool `json:"would_skip"`
		} `json:"fleetra"`
		Eqgrp *struct {
			Flag bool `json:"flag"`
		} `json:"eqgrp"`
		BotDepth *struct {
			NFill *int64 `json:"n_fill"`
			N     *int64 `json:"n"`
		} `json:"botdepth"`
		Crowd json.RawMessage `json:"crowdexit"`
		Sch   *struct {
			TxBehind *int64 `json:"tx_behind"`
		} `json:"sch"`
	}
	if json.Unmarshal(line, &o) != nil || o.W == nil {
		return
	}
	A.seeT(o.T)
	if o.TxBehind == nil && o.Sch != nil { // dip69 SCH: its fill part's tx_behind (the top level's from dip63 on)
		o.TxBehind = o.Sch.TxBehind
	}
	f := &FillInfo{Sess: int64(A.Sess), W: *o.W, Mint: o.Mint, Sig: o.Sig, Kind: o.Kind, T: o.T, Slot: o.Slot, Idx: o.Idx, SlotsSend: o.SAS,
		Path: o.Path, Client: o.Client, SolIn: o.SolIn, Spend: o.Spend}
	if f.Kind == "" {
		f.Kind = "t2"
	}
	if o.TxBehind != nil {
		f.TxBehind, f.HasTxBehind = *o.TxBehind, true
	}
	if o.SAT != nil {
		f.SlotsTrig, f.HasSlotsTrig = *o.SAT, true
	}
	if o.Trig != nil {
		f.TrigIdx, f.TrigSrc, f.HasTrig = o.Trig.Idx, o.Trig.Src, true
	}
	if o.BotDepth != nil {
		if o.BotDepth.NFill != nil {
			f.BotDepth, f.HasBotDepth = *o.BotDepth.NFill, true
		} else if o.BotDepth.N != nil {
			f.BotDepth, f.HasBotDepth = *o.BotDepth.N, true
		}
	}
	if o.Ann != nil {
		for i, h := range o.Ann.Holders {
			if i >= 8 {
				break
			}
			f.Holders = append(f.Holders, Holder{W: h.W, Pct: h.Pct, Risk: h.Risk})
		}
	}
	if o.SmallFloor != nil && o.SmallFloor.Would {
		f.Flags = append(f.Flags, "HOLDFLOOR")
	}
	if o.Fleetra != nil && o.Fleetra.Would {
		f.Flags = append(f.Flags, "FLEETSHIELD")
	}
	if len(o.Crowd) > 0 && !bytes.Equal(o.Crowd, []byte("null")) {
		f.CrowdExit = crowdVerdict(o.Crowd)
		if f.CrowdExit == "would" || f.CrowdExit == "abort" || f.CrowdExit == "fail" {
			f.Flags = append(f.Flags, "CROWDEXIT")
		}
	}
	k := sk(A.Sess, *o.W, o.Mint)
	if _, ok := A.Fills[k]; !ok {
		A.Order = append(A.Order, k)
	}
	A.Fills[k] = f
}

// crowdVerdict: dip68's CROWDEXIT verdict on a fill, read loosely ("would" / "pass" / its mode), whatever its shape.
func crowdVerdict(raw json.RawMessage) string {
	var o map[string]any
	if json.Unmarshal(raw, &o) != nil {
		return "?"
	}
	for _, k := range []string{"would_abort", "would", "abort", "fail"} {
		if b, ok := o[k].(bool); ok {
			if b {
				return "would"
			}
			return "pass"
		}
	}
	if v, ok := o["verdict"].(string); ok {
		return v
	}
	return "?"
}

func (A *Acc) tape(line []byte) {
	var o struct {
		Mint string `json:"mint"`
		Slot int64  `json:"slot"`
		Idx  int64  `json:"idx"`
		Buy  bool   `json:"buy"`
		Sol  int64  `json:"sol"`
		User string `json:"user"`
	}
	if json.Unmarshal(line, &o) != nil || o.Mint == "" {
		return
	}
	k := sk(A.Sess, o.Mint)
	if len(A.Tape[k]) >= 400 {
		return
	}
	A.Tape[k] = append(A.Tape[k], TapeRow{Slot: o.Slot, Idx: o.Idx, Buy: o.Buy, Sol: o.Sol, User: o.User})
}

func (A *Acc) flow(line []byte) {
	var o struct {
		W      *int64 `json:"w"`
		Mint   string `json:"mint"`
		Closed string `json:"closed"`
		Tot1   *struct {
			Buy, Sell float64
		} `json:"tot1"`
		Tot2 *struct {
			Buy, Sell float64
		} `json:"tot2"`
	}
	if json.Unmarshal(line, &o) != nil || o.W == nil {
		return
	}
	f := &FlowInfo{Closed: o.Closed}
	if o.Tot1 != nil {
		f.Buy1, f.Sell1 = o.Tot1.Buy, o.Tot1.Sell
	}
	if o.Tot2 != nil {
		f.Buy2, f.Sell2 = o.Tot2.Buy, o.Tot2.Sell
	}
	A.Flow[sk(A.Sess, *o.W, o.Mint)] = f
}

func (A *Acc) realized(line []byte) {
	var o struct {
		W    *int64 `json:"w"`
		Mint string `json:"mint"`
		Pnl  *int64 `json:"pnl"`
		Wh   *struct {
			N      int64   `json:"n"`
			Sum    float64 `json:"sum"`
			Wallet string  `json:"wallet"`
		} `json:"wh"`
		Cr *struct {
			Creator string `json:"creator"`
		} `json:"cr"`
	}
	if json.Unmarshal(line, &o) != nil || o.W == nil {
		return
	}
	r := &RealInfo{}
	if o.Pnl != nil {
		r.Pnl = *o.Pnl
	}
	if o.Wh != nil {
		r.WhWallet, r.WhN, r.WhSum, r.HasWh = o.Wh.Wallet, o.Wh.N, o.Wh.Sum, true
	}
	if o.Cr != nil {
		r.Creator = o.Cr.Creator
	}
	A.Real[sk(A.Sess, *o.W, o.Mint)] = r
}

func (A *Acc) close(line []byte) {
	var o struct {
		W    *int64  `json:"w"`
		Mint string  `json:"mint"`
		Why  string  `json:"exit_why"`
		Sell []int64 `json:"sell_land"`
	}
	if json.Unmarshal(line, &o) != nil || o.W == nil {
		return
	}
	c := &CloseInfo{Exit: o.Why}
	if len(o.Sell) >= 2 {
		c.SellSlot, c.SellIdx = o.Sell[0], o.Sell[1]
	}
	A.Close[sk(A.Sess, *o.W, o.Mint)] = c
}

func (A *Acc) lr1Dec(line []byte) {
	var o struct {
		Mode  string `json:"mode"`
		Would bool   `json:"would_fire"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	A.LR1.Decisions++
	if o.Would {
		A.LR1.Would++
	}
	if o.Mode != "" {
		A.LR1.Mode = o.Mode
	}
}

func (A *Acc) lr1Paper(line []byte) {
	var o struct {
		Groups map[string]map[string]float64 `json:"groups"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	A.LR1.Papers++
	for g, m := range o.Groups {
		A.LR1.Groups[g] += m["cal"]
		if g == "S30" {
			A.LR1.Cal += m["cal"]
			if m["fill"] > 0 {
				A.LR1.PaperFills++
			}
		}
	}
}

func (A *Acc) preload(ev string, line []byte) {
	name := strings.TrimSuffix(strings.TrimPrefix(ev, "presend_live_"), "_preload")
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return
	}
	p := &Preload{AgeMin: -1}
	src := o
	if x, ok := o["preload"].(map[string]any); ok {
		src = x
	}
	if b, ok := src["ok"].(bool); ok {
		p.OK = b
	} else if b, ok := o["ok"].(bool); ok {
		p.OK = b
	} else {
		p.OK = true
	}
	if h, ok := src["hours"].(float64); ok {
		p.Hours = h
	}
	built := 0.0
	if hd, ok := src["head"].(map[string]any); ok {
		if b, ok := hd["built"].(float64); ok {
			built = b
		}
	}
	if built > 0 && A.T0 > 0 {
		p.AgeMin = (float64(A.T0)/1e9 - built) / 60
	}
	if name == "pd7v_list" {
		name = "pd7"
	}
	if _, seen := A.Preloads[name]; seen && name != "hm1" {
		return // the start's preload; later reloads do not change "at start"
	}
	A.Preloads[name] = p
}

// FillsInOrder: the fills in record order.
func (A *Acc) FillsInOrder() []*FillInfo {
	out := make([]*FillInfo, 0, len(A.Order))
	for _, k := range A.Order {
		if f := A.Fills[k]; f != nil {
			out = append(out, f)
		}
	}
	return out
}

// HoldTrades: the taped trades by others between our buy (slot, idx) and our sell (slot, idx); sell = (0, 0) = to the
// end of the tape. Our own wallet is the user of the taped row at our buy.
func (A *Acc) HoldTrades(sess int64, mint string, buySlot, buyIdx, sellSlot, sellIdx int64) []TapeRow {
	rows := A.Tape[sk(sess, mint)]
	us := ""
	for _, r := range rows {
		if r.Slot == buySlot && r.Idx == buyIdx {
			us = r.User
		}
	}
	if len(rows) == 0 {
		return nil
	}
	s := append([]TapeRow(nil), rows...)
	sort.SliceStable(s, func(i, j int) bool {
		if s[i].Slot != s[j].Slot {
			return s[i].Slot < s[j].Slot
		}
		return s[i].Idx < s[j].Idx
	})
	var out []TapeRow
	for _, r := range s {
		if r.Slot < buySlot || (r.Slot == buySlot && r.Idx <= buyIdx) {
			continue
		}
		if sellSlot > 0 && (r.Slot > sellSlot || (r.Slot == sellSlot && r.Idx >= sellIdx)) {
			break
		}
		if us != "" && r.User == us {
			continue
		}
		out = append(out, r)
	}
	return out
}
