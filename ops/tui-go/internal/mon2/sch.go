package mon2

// dip69 SCH, the scheduled-dumper pre-send arm (engine ps69_sch.rs; the records: sniper-dip69-build/SCH_RECORDS.md). A ledger
// wallet's first 3% crossing arms a window [a, e] from its own clock; LOG writes would-arms and would-windows with a paper P&L,
// LIVE opens real pre-send windows on T2's path. Its own records feed SchAcc: the hot key's mode (presend_live_ledger_mode
// dip69: a change, a refusal, HELD at the first read, a budget / stage-1 stop back to log), the ledger (sch_ledger), the gates'
// refusals (presend_sch_skip), the would-arms (presend_sch_would_arm), the would-windows' end and paper (presend_sch_window_end),
// the engine's minute status (sch_status: stage 0's numbers, the live counters, the keys), sch_budget and run_end.dip69_sch.
// Its LIVE money is never summed here: the live records carry "kind": "sch" and count in v1's P&L BY ARM KIND (core, the
// generic kinds), so in NET exactly like every other pre-send kind; ARMS reads that row.

import (
	"encoding/json"
	"fmt"
	"math"
	"sort"
	"strings"

	"dipmon/internal/core"
)

// the stage lines of the spec (SCH_RECORDS.md; the engine's STAGE0_* / MODEL_MSOL)
const (
	schArmsLo, schArmsHi = 300.0, 400.0 // would-arms per day
	schInMin             = 0.55         // W's >= 50% sell inside [a, e]
	schModel             = 24.8         // the study's paper per would-fill at the T2 size (mSOL)
	schFillsMin          = 150          // would-fills before the paper line is judged
)

// SchCnt: SCH's counts from its own records.
type SchCnt struct {
	T0, T1           int64            // first / newest SCH record (ns)
	WouldArms        int64            // presend_sch_would_arm
	WouldLive        int64            // of those, a live window
	NotArmed         map[string]int64 // live, not armed: why
	Role             map[string]int64
	Skips            map[string]int64 // presend_sch_skip by why
	Ended            int64            // presend_sch_window_end
	Ends             map[string]int64
	D50In, WSoldIn   int64 // W's >= 50% sell in [a, e] (the stage-0 metric); W sold after the arm inside the window
	WouldFills       int64 // windows with a would-fill
	Paper, PaperT2   float64
	PaperN, PaperNT2 int64   // would-fills with a final net (the engine's paper_n)
	Size, SizeT2     float64 // the paper sizes (SOL)
}

func newSchCnt() SchCnt {
	return SchCnt{NotArmed: map[string]int64{}, Role: map[string]int64{}, Skips: map[string]int64{}, Ends: map[string]int64{}}
}

// SchLedger: the newest sch_ledger record.
type SchLedger struct {
	Seen, OK, InUse bool
	Wallets, Pass   int64
	Days            int64
	Built, First    string
	Last, Path, Err string
}

// SchStatus: the newest sch_status of the session (the engine's own counters).
type SchStatus struct {
	T                      int64
	Mode                   string
	Held                   bool
	Budget, BudgetWhat     string
	WouldArms, Ended       int64
	WouldFills, D50In      int64
	Paper, PaperT2         float64
	PaperN, PaperNT2       int64
	Size                   float64
	HasStage0              bool
	ArmsDay, WIn, MsolT2   float64
	ArmsOK, WInOK, PaperOK bool
	S0Fills                int64
	Model                  float64
	Live                   SchLive
}

// SchLive: sch_status.live (lamports).
type SchLive struct {
	Arms, Open, Tries, Lands, Failed int64
	FeeFailed, FeeToday, Fills       int64
	Closed, Unsold, Realized         int64
	RealizedN, Superseded            int64
	NotArmed                         map[string]int64
}

// SchAcc: dip69's SCH from its records (absent: N == 0).
type SchAcc struct {
	N          int64
	Sess       int    // the session Cur / Stat belong to (the engine's counters restart with each)
	Mode       string // off | log | live: the engine's, from its newest record
	ModeT      int64
	Held       bool   // the first read said live: held at log until the key reads something else
	Budget     string // the budget / stage-1 stop that sent it back to log ("" = none)
	BudgetWhat string
	Stage1     bool
	BudgetT    int64
	Refused    string             // the newest refusal (a dry run's live, a bad value)
	Keys       map[string]float64 // the numeric keys in force (sch_size, sch_k, sch_max_fills, ...)
	Led        SchLedger
	Run        SchCnt     // the whole journal (the card, the chart)
	Cur        SchCnt     // this session (stage 0's fallback)
	Stat       *SchStatus // the newest sch_status of this session
	EndMode    string     // run_end.dip69_sch's mode ("" = no run_end)
}

func newSchAcc() *SchAcc {
	return &SchAcc{Mode: "off", Keys: map[string]float64{}, Run: newSchCnt(), Cur: newSchCnt()}
}

func (c *SchCnt) see(t int64) {
	if t <= 0 {
		return
	}
	if c.T0 == 0 || t < c.T0 {
		c.T0 = t
	}
	if t > c.T1 {
		c.T1 = t
	}
}

// schEv: the record types SCH consumes (presend_live_ledger_mode only when it is dip69's; run_end is looked at too).
func schEv(e string) bool {
	return strings.HasPrefix(e, "presend_sch_") || strings.HasPrefix(e, "sch_")
}

// schFeed: SCH's records (true = consumed: no other v2 reader wants them).
func (A *Acc) schFeed(e string, line []byte) bool {
	switch {
	case e == "presend_live_ledger_mode":
		if !strings.Contains(string(line), `"dip69"`) {
			return false
		}
		A.schMode(line)
		return false // core's control state reads it too
	case e == "run_end":
		if strings.Contains(string(line), `"dip69_sch"`) {
			A.schEnd(line)
		}
		return false
	case !schEv(e):
		return false
	}
	S := A.schOf()
	S.N++
	switch e {
	case "presend_sch_would_arm":
		var o struct {
			T        int64   `json:"t"`
			Mode     string  `json:"mode"`
			W        *int64  `json:"w"`
			NotArmed *string `json:"not_armed"`
			Role     string  `json:"role"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		A.seeT(o.T)
		S.seeMode(o.Mode, o.T)
		for _, c := range []*SchCnt{&S.Run, &S.Cur} {
			c.see(o.T)
			c.WouldArms++
			if o.Role != "" {
				c.Role[o.Role]++
			}
			if o.W != nil {
				c.WouldLive++
			} else if o.NotArmed != nil && *o.NotArmed != "" {
				c.NotArmed[*o.NotArmed]++
			}
		}
	case "presend_sch_skip":
		var o struct {
			T   int64  `json:"t"`
			Why string `json:"why"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		for _, c := range []*SchCnt{&S.Run, &S.Cur} {
			c.see(o.T)
			c.Skips[o.Why]++
		}
	case "presend_sch_window_end":
		A.schEnd1(S, line)
	case "sch_status":
		A.schStatus(S, line)
	case "sch_ledger":
		var o struct {
			T       int64           `json:"t"`
			OK      bool            `json:"ok"`
			Path    string          `json:"path"`
			Wallets int64           `json:"wallets"`
			Pass    int64           `json:"pass_rule"`
			Built   json.RawMessage `json:"built"`
			Days    json.RawMessage `json:"days"`
			First   json.RawMessage `json:"first_day"`
			Last    json.RawMessage `json:"last_day"`
			Err     string          `json:"err"`
			InUse   bool            `json:"in_use"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		S.Cur.see(o.T)
		S.Run.see(o.T)
		if !o.OK {
			S.Led.Seen, S.Led.Err, S.Led.InUse = true, o.Err, o.InUse
			if !o.InUse {
				S.Led.OK = false
			}
			return true
		}
		S.Led = SchLedger{Seen: true, OK: true, InUse: true, Wallets: o.Wallets, Pass: o.Pass, Path: o.Path, Built: rawText(o.Built), First: rawText(o.First),
			Last: rawText(o.Last)}
		var d float64
		if json.Unmarshal(o.Days, &d) == nil {
			S.Led.Days = int64(d)
		}
	case "sch_budget":
		var o struct {
			T      int64  `json:"t"`
			Why    string `json:"why"`
			What   string `json:"what"`
			Stage1 bool   `json:"stage1_stop"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		S.Cur.see(o.T)
		S.Run.see(o.T)
		S.Budget, S.BudgetWhat, S.Stage1, S.BudgetT = o.Why, o.What, o.Stage1, o.T
		S.Mode, S.ModeT = "log", o.T
	}
	return true
}

// rawText: a JSON string's text, else the value as written ("" for null / absent).
func rawText(r json.RawMessage) string {
	if len(r) == 0 || string(r) == "null" {
		return ""
	}
	var s string
	if json.Unmarshal(r, &s) == nil {
		return s
	}
	return string(r)
}

// schOf: SCH's accumulator; a new session starts its own counters (the engine's restart with it), its mode off until its
// first record says otherwise.
func (A *Acc) schOf() *SchAcc {
	if A.Sch == nil {
		A.Sch = newSchAcc()
		A.Sch.Sess = A.Sess
	}
	S := A.Sch
	if S.Sess != A.Sess {
		S.Sess = A.Sess
		S.Cur, S.Stat = newSchCnt(), nil
		S.Mode, S.ModeT, S.Held, S.Budget, S.BudgetWhat, S.Stage1, S.Refused = "off", 0, false, "", "", false, ""
	}
	return S
}

// schNow: SCH as the board shows it: a later session without any SCH record yet (a restart with the key off / absent) is off,
// its counters empty (a copy: the board never changes the accumulator).
func (A *Acc) schNow() *SchAcc {
	S := A.Sch
	if S == nil || S.Sess == A.Sess {
		return S
	}
	c := *S
	c.Cur, c.Stat = newSchCnt(), nil
	c.Mode, c.ModeT, c.Held, c.Budget, c.BudgetWhat, c.Stage1, c.Refused = "off", 0, false, "", "", false, ""
	return &c
}

func (S *SchAcc) seeMode(m string, t int64) {
	m = strings.ToLower(m)
	if (m == "log" || m == "live" || m == "off") && t >= S.ModeT {
		S.Mode, S.ModeT = m, t
	}
}

// schMode: presend_live_ledger_mode with a dip69 part: a change ({dip69: {sch: {sch: mode, ...keys}}}), a budget back to log
// (+ "budget"), a refusal ({ok: false, key, err, dip69: true}; err "held": the first read said live).
func (A *Acc) schMode(line []byte) {
	var o struct {
		T      int64           `json:"t"`
		OK     bool            `json:"ok"`
		Key    string          `json:"key"`
		Err    string          `json:"err"`
		Budget string          `json:"budget"`
		Dip69  json.RawMessage `json:"dip69"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	if !o.OK {
		if !strings.HasPrefix(o.Key, "sch") {
			return
		}
		S := A.schOf()
		S.N++
		S.Cur.see(o.T)
		S.Run.see(o.T)
		if o.Key == "sch" && o.Err == "held" {
			S.Held = true
			S.seeMode("log", o.T)
			return
		}
		S.Refused = o.Key + ": " + o.Err
		return
	}
	var d struct {
		Sch map[string]json.RawMessage `json:"sch"`
	}
	if json.Unmarshal(o.Dip69, &d) != nil || d.Sch == nil {
		return
	}
	S := A.schOf()
	S.N++
	S.Cur.see(o.T)
	S.Run.see(o.T)
	if r, ok := d.Sch["sch"]; ok {
		m := rawText(r)
		S.seeMode(m, o.T)
		switch {
		case o.Budget != "":
			S.Held = false
			if S.Budget == "" {
				S.Budget, S.BudgetT = o.Budget, o.T
			}
		case m == "live" || m == "off": // live again, or off: no hold, no budget (the engine clears both)
			S.Held, S.Budget, S.BudgetWhat, S.Stage1 = false, "", "", false
		}
	}
	S.keys(d.Sch)
}

func (S *SchAcc) keys(m map[string]json.RawMessage) {
	for k, r := range m {
		var f float64
		if json.Unmarshal(r, &f) == nil {
			S.Keys[k] = f
		}
	}
}

// schEnd1: one would-window's end (the paper at sch_size and at the run's T2 size).
func (A *Acc) schEnd1(S *SchAcc, line []byte) {
	type paper struct {
		Size *float64 `json:"size"`
		Net  *float64 `json:"net"`
		Why  *string  `json:"why"`
	}
	var o struct {
		T    int64  `json:"t"`
		Mode string `json:"mode"`
		Mint string `json:"mint"`
		Role string `json:"role"`
		W    *int64 `json:"w"`
		End  struct {
			Why string `json:"why"`
		} `json:"end"`
		LiveEnd *string         `json:"live_end"`
		D50In   bool            `json:"w_d50_in_window"`
		WSoldIn bool            `json:"w_sold_in_window"`
		WSell   json.RawMessage `json:"w_sell"`
		Fill    json.RawMessage `json:"would_fill"`
		Paper   paper           `json:"paper"`
		PaperT2 paper           `json:"paper_t2"`
		E       int64           `json:"e"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	A.seeT(o.T)
	S.seeMode(o.Mode, o.T)
	fill := len(o.Fill) > 0 && string(o.Fill) != "null"
	// W sold after the arm inside the window (the engine's w_sold_in: its first sell after the arm at or before e)
	wsold := false
	if len(o.WSell) > 0 && string(o.WSell) != "null" {
		var s struct {
			Slot int64 `json:"slot"`
		}
		if json.Unmarshal(o.WSell, &s) == nil {
			wsold = s.Slot <= o.E
		}
	}
	for _, c := range []*SchCnt{&S.Run, &S.Cur} {
		c.see(o.T)
		c.Ended++
		c.Ends[o.End.Why]++
		if o.D50In {
			c.D50In++
		}
		if wsold {
			c.WSoldIn++
		}
		if fill {
			c.WouldFills++
		}
		if o.Paper.Net != nil {
			c.Paper += *o.Paper.Net
			if fill {
				c.PaperN++
			}
		}
		if o.PaperT2.Net != nil {
			c.PaperT2 += *o.PaperT2.Net
			if fill {
				c.PaperNT2++
			}
		}
		if o.Paper.Size != nil {
			c.Size = *o.Paper.Size
		}
		if o.PaperT2.Size != nil {
			c.SizeT2 = *o.PaperT2.Size
		}
	}
	// the chart and the recent list: the paper at the SCH size, why = the paper's exit and how the window ended
	v := 0.0
	if o.Paper.Net != nil {
		v = *o.Paper.Net
	}
	why := strings.ReplaceAll(o.End.Why, "_", " ")
	if fill && o.Paper.Why != nil && *o.Paper.Why != "" {
		why = *o.Paper.Why + " · " + why
	}
	if o.LiveEnd != nil && *o.LiveEnd == "filled" {
		why += " · live filled"
	}
	A.paperOf("sch").add(o.T, o.Mint, v, fill, why)
}

func (A *Acc) schStatus(S *SchAcc, line []byte) {
	type pn struct {
		Net  float64 `json:"net"`
		N    int64   `json:"n"`
		Size float64 `json:"size"`
	}
	var o struct {
		T          int64   `json:"t"`
		Mode       string  `json:"mode"`
		Held       bool    `json:"held"`
		Budget     *string `json:"budget"`
		BudgetWhat *string `json:"budget_what"`
		WouldArms  int64   `json:"would_arms"`
		Ended      int64   `json:"ended"`
		D50In      int64   `json:"w_d50_in"`
		WouldFills int64   `json:"would_fills"`
		Paper      pn      `json:"paper"`
		PaperT2    pn      `json:"paper_t2"`
		Stage0     *struct {
			ArmsDay float64 `json:"arms_per_day"`
			ArmsOK  bool    `json:"arms_ok"`
			WIn     float64 `json:"w_in_window"`
			WInOK   bool    `json:"w_in_ok"`
			Msol    float64 `json:"paper_msol_per_fill_t2"`
			PaperOK bool    `json:"paper_ok"`
			Fills   int64   `json:"would_fills"`
			Model   float64 `json:"model_msol"`
		} `json:"stage0"`
		Live *struct {
			Arms       int64            `json:"arms"`
			Open       int64            `json:"open"`
			NotArmed   map[string]int64 `json:"not_armed"`
			Tries      int64            `json:"tries"`
			Lands      int64            `json:"lands"`
			Failed     int64            `json:"failed"`
			FeeFailed  int64            `json:"fee_failed"`
			FeeToday   int64            `json:"fee_today"`
			Fills      int64            `json:"fills"`
			Closed     int64            `json:"closed"`
			Unsold     int64            `json:"unsold"`
			Realized   int64            `json:"realized"`
			RealizedN  int64            `json:"realized_n"`
			Superseded int64            `json:"superseded"`
		} `json:"live"`
		Keys   map[string]json.RawMessage `json:"keys"`
		Ledger json.RawMessage            `json:"ledger"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	A.seeT(o.T)
	S.Cur.see(o.T)
	S.Run.see(o.T)
	st := &SchStatus{T: o.T, Mode: strings.ToLower(o.Mode), Held: o.Held, WouldArms: o.WouldArms, Ended: o.Ended, WouldFills: o.WouldFills, D50In: o.D50In,
		Paper: o.Paper.Net, PaperN: o.Paper.N, Size: o.Paper.Size, PaperT2: o.PaperT2.Net, PaperNT2: o.PaperT2.N}
	if o.Budget != nil {
		st.Budget = *o.Budget
	}
	if o.BudgetWhat != nil {
		st.BudgetWhat = *o.BudgetWhat
	}
	if s := o.Stage0; s != nil {
		st.HasStage0 = true
		st.ArmsDay, st.ArmsOK, st.WIn, st.WInOK, st.MsolT2, st.PaperOK, st.S0Fills, st.Model = s.ArmsDay, s.ArmsOK, s.WIn, s.WInOK, s.Msol, s.PaperOK, s.Fills, s.Model
	}
	if l := o.Live; l != nil {
		st.Live = SchLive{Arms: l.Arms, Open: l.Open, Tries: l.Tries, Lands: l.Lands, Failed: l.Failed, FeeFailed: l.FeeFailed, FeeToday: l.FeeToday, Fills: l.Fills,
			Closed: l.Closed, Unsold: l.Unsold, Realized: l.Realized, RealizedN: l.RealizedN, Superseded: l.Superseded, NotArmed: l.NotArmed}
	}
	S.Stat = st
	// the status is the engine's state at its time: mode, hold and budget
	if o.T >= S.ModeT {
		S.Mode, S.ModeT, S.Held = st.Mode, o.T, st.Held
		if st.Budget != "" {
			if S.Budget != st.Budget {
				S.BudgetWhat, S.Stage1 = st.BudgetWhat, strings.HasPrefix(st.Budget, "sch_stop")
			}
			S.Budget = st.Budget
			if st.BudgetWhat != "" {
				S.BudgetWhat = st.BudgetWhat
			}
		} else {
			S.Budget, S.BudgetWhat, S.Stage1 = "", "", false
		}
	}
	S.keys(o.Keys)
	if p := rawText(o.Keys["sch_ledger"]); p != "" && S.Led.Path == "" {
		S.Led.Path = p
	}
}

// schEnd: run_end.dip69_sch (the engine's mode, hold and budget at its end).
func (A *Acc) schEnd(line []byte) {
	var o struct {
		T   int64 `json:"t"`
		Sch *struct {
			Mode   string  `json:"mode"`
			Held   bool    `json:"held"`
			Budget *string `json:"budget"`
		} `json:"dip69_sch"`
	}
	if json.Unmarshal(line, &o) != nil || o.Sch == nil {
		return
	}
	S := A.schOf()
	S.N++
	S.EndMode = strings.ToLower(o.Sch.Mode)
	if o.T >= S.ModeT {
		S.Mode, S.Held = S.EndMode, o.Sch.Held
		if o.T > 0 {
			S.ModeT = o.T
		}
		if o.Sch.Budget != nil && *o.Sch.Budget != "" {
			S.Budget = *o.Sch.Budget
		}
	}
}

// ------------------------------------------------------------------------------------------------- the board

// SchView: the SCH card's numbers (ARMS).
type SchView struct {
	Mode       string `json:"mode"` // off | log | live (the engine's)
	Held       bool   `json:"held,omitempty"`
	Budget     string `json:"budget,omitempty"`
	BudgetWhat string `json:"budget_what,omitempty"`
	Stage1     bool   `json:"stage1_stop,omitempty"`
	Refused    string `json:"refused,omitempty"`
	// paper over the run (its records)
	WouldArms  int64   `json:"would_arms"`
	WouldLive  int64   `json:"would_live"`
	NotArmed   string  `json:"not_armed,omitempty"`
	Ended      int64   `json:"ended"`
	WouldFills int64   `json:"would_fills"`
	Paper      float64 `json:"paper"` // SOL at Size
	PaperN     int64   `json:"paper_n"`
	Size       float64 `json:"size"`
	PaperT2    float64 `json:"paper_t2"` // SOL at SizeT2 (the run's T2 size)
	PaperNT2   int64   `json:"paper_n_t2"`
	SizeT2     float64 `json:"size_t2"`
	// live: v1's P&L BY ARM KIND row "sch" (NET's part: realized + rent back - failed tries' fees)
	Real      int64  `json:"real"`
	Rent      int64  `json:"rent"`
	Fees      int64  `json:"fees"`
	FeeN      int64  `json:"fee_n"`
	Sent      int64  `json:"sent"`
	Arms      int64  `json:"arms"`
	Ledger    string `json:"ledger"`
	LedgerBad bool   `json:"ledger_bad,omitempty"`
}

// schRow: the ARMS / NOW row of SCH (after the generic rows: the engine's mode wins over the control section's).
func (b *Board) schRow(r *ArmRow, A *Acc) {
	S := A.schNow()
	r.Mode = normMode(S.Mode)
	r.Would, r.HasWould = S.Run.WouldFills, true
	if S.Run.Ended > 0 {
		r.Paper, r.HasPaper = S.Run.Paper, true
		r.PaperWhy = "the engine's would-windows at its size: T2's exit after the tip + 2 tx and the failed tries"
	}
	switch {
	case S.Budget != "":
		r.Mode = "LOG"
		w := "budget"
		if S.Stage1 || strings.HasPrefix(S.Budget, "sch_stop") {
			w = "stage-1 stop"
		}
		r.Status = "back to log: " + w + " " + strings.TrimPrefix(S.Budget, "sch_")
	case S.Held:
		r.Mode = "LOG"
		r.Status = "HELD at log (write log, then live)"
	}
	if !S.Led.OK && S.Led.Seen && !S.Led.InUse && S.Mode != "off" {
		r.Status = "ledger NOT loaded: nothing arms"
	}
}

// sch: the SCH view's cards, limits, stage lines and ledger line.
func (av *ArmView) sch(A *Acc, b *Board, v *core.View, hours float64) {
	S := A.schNow()
	sv := &SchView{Mode: S.Mode, Held: S.Held, Budget: S.Budget, BudgetWhat: S.BudgetWhat, Stage1: S.Stage1 || strings.HasPrefix(S.Budget, "sch_stop"), Refused: S.Refused,
		WouldArms: S.Run.WouldArms, WouldLive: S.Run.WouldLive, Ended: S.Run.Ended, WouldFills: S.Run.WouldFills, Paper: S.Run.Paper, PaperN: S.Run.PaperN,
		Size: S.Run.Size, PaperT2: S.Run.PaperT2, PaperNT2: S.Run.PaperNT2, SizeT2: S.Run.SizeT2}
	if sz, ok := S.Keys["sch_size"]; ok && sv.Size == 0 {
		sv.Size = sz
	}
	if len(S.Run.NotArmed) > 0 {
		var ks []string
		for k := range S.Run.NotArmed {
			ks = append(ks, k)
		}
		sort.Slice(ks, func(i, j int) bool {
			if S.Run.NotArmed[ks[i]] != S.Run.NotArmed[ks[j]] {
				return S.Run.NotArmed[ks[i]] > S.Run.NotArmed[ks[j]]
			}
			return ks[i] < ks[j]
		})
		var p []string
		for _, k := range ks {
			p = append(p, fmt.Sprintf("%d %s", S.Run.NotArmed[k], strings.ReplaceAll(k, "_", " ")))
		}
		sv.NotArmed = strings.Join(p, ", ")
	}
	if kr, _ := v.KindRows(); v.PS.Active {
		for _, k := range kr {
			if k.Kind == "sch" {
				sv.Real, sv.Rent, sv.Fees, sv.FeeN, sv.Sent, sv.Arms = k.Real, k.Rent, k.Fees, k.FeeN, k.Sent, k.Arms
			}
		}
	}
	// the ledger line
	L := S.Led
	switch {
	case L.Seen && L.OK:
		days := ""
		if L.First != "" && L.Last != "" {
			days = " · days " + L.First + ".." + L.Last
		}
		built := ""
		if b := L.Built; len(b) >= 10 && b[4] == '-' { // "2026-12-07T21:04:00Z" -> 12-07
			built = " · built " + b[5:10]
		} else if b != "" {
			built = " · built " + cut(b, 12)
		}
		sv.Ledger = fmt.Sprintf("ledger %s wallets · %s pass%s%s", core.IC(L.Wallets), core.IC(L.Pass), days, built)
	case L.Seen && L.InUse:
		sv.Ledger, sv.LedgerBad = "ledger: a re-read failed ("+cut(L.Err, 60)+"): the old one stays", true
	case L.Seen:
		sv.Ledger, sv.LedgerBad = "ledger NOT loaded ("+cut(L.Err, 60)+"): nothing arms", true
	case S.Mode != "off":
		sv.Ledger = "ledger: not loaded yet"
	}
	av.Sch = sv
	// the card's setup
	parts := []string{}
	if sv.Size > 0 {
		parts = append(parts, core.F(sv.Size, 2)+" ◎")
	}
	if k, ok := S.Keys["sch_k"]; ok {
		parts = append(parts, fmt.Sprintf("%.0f tries/slot", k))
	}
	parts = append(parts, "T2's exit")
	av.Setup = strings.Join(parts, " · ")
	av.PaperWhy = "paper = the engine's would-windows: T2's exit after the tip + 2 tx and the failed tries"
	av.Empty = "" // its records are there (would-arms whose windows have not ended yet: the stage lines say so)
	if hours > 0.05 && av.HasPaper {
		av.PPerH = av.Paper / hours
	}
	// LIMITS (live, or with live fills): the engine's budgets against its keys (its status when it wrote one this session)
	key := func(k string, def float64) float64 {
		if x, ok := S.Keys[k]; ok && x > 0 {
			return x
		}
		return def
	}
	st := S.Stat
	liveSeen := S.Mode == "live" || av.HasLive || sv.Sent > 0 || S.Budget != "" || (st != nil && st.Live.Arms > 0)
	var fills, feeToday, loss float64
	feeLbl := "failed-try fees today"
	if st != nil && (st.Live.Arms > 0 || st.Live.Fills > 0 || st.Live.Tries > 0) {
		fills, feeToday, loss = float64(st.Live.Fills), float64(st.Live.FeeToday)/lamF, math.Max(0, -float64(st.Live.Realized))/lamF
	} else {
		fills, feeToday, loss = float64(av.LiveN), float64(sv.Fees)/lamF, math.Max(0, -float64(sv.Real))/lamF
		feeLbl = "failed-try fees (run)"
	}
	if liveSeen {
		av.Budgets = append(av.Budgets, Budget{"fills", fills, key("sch_max_fills", 150), ""}, Budget{feeLbl, feeToday, key("sch_fee_cap", 0.3), "◎"},
			Budget{"realized loss", loss, key("sch_loss_cap", 0.15), "◎"})
	}
	// STAGE 0 (the pass lines of the spec): the engine's status of this session, else counted from its records
	var perDay, inw, msol float64
	var nf int64
	var armsOK, inOK, paperOK bool
	paperNet := 0.0
	src := ""
	if st != nil && st.HasStage0 {
		perDay, inw, msol, nf, armsOK, inOK, paperOK = st.ArmsDay, st.WIn, st.MsolT2, st.S0Fills, st.ArmsOK, st.WInOK, st.PaperOK
		paperNet = st.PaperT2
	} else {
		c := S.Cur
		if h := float64(c.T1-c.T0) / 3.6e12; h > 0.05 {
			perDay = float64(c.WouldArms) / h * 24
		}
		if c.Ended > 0 {
			inw = float64(c.D50In) / float64(c.Ended)
		}
		if c.PaperNT2 > 0 {
			msol = c.PaperT2 / float64(c.PaperNT2) * 1e3
		}
		nf, paperNet = c.PaperNT2, c.PaperT2
		armsOK, inOK = perDay >= schArmsLo && perDay <= schArmsHi, inw >= schInMin
		paperOK = nf >= schFillsMin && msol >= 0.5*schModel && paperNet > 0
		src = " (counted)"
	}
	var s0 []Stage
	if S.Cur.WouldArms > 0 || (st != nil && st.WouldArms > 0) || S.Mode != "off" {
		s0 = append(s0,
			Stage{Text: fmt.Sprintf("stage 0: would-arms %.0f/day (pass %.0f-%.0f)%s", perDay, schArmsLo, schArmsHi, src), Value: perDay, Target: schArmsLo, Pass: armsOK},
			Stage{Text: fmt.Sprintf("stage 0: W's ≥50%% sell in window %.0f%% (pass ≥%.0f%%)", inw*100, schInMin*100), Value: inw * 100, Target: schInMin * 100, Pass: inOK})
		ps := Stage{Text: fmt.Sprintf("stage 0: paper %+.1f of ≥%.1f mSOL/fill at T2 · n %d/%d", msol, 0.5*schModel, nf, schFillsMin),
			Value: msol, Target: 0.5 * schModel, Pass: paperOK}
		if !paperOK && nf < schFillsMin {
			ps.Wait = true
		}
		s0 = append(s0, ps)
	}
	// STAGE 1's stops (live): the mean (realized - failed-try fees) per fill, the median tx_behind of the last hours' fills
	if liveSeen {
		after, smean := key("sch_stop_after", 60), -2.0
		if x, ok := S.Keys["sch_stop_mean"]; ok {
			smean = x
		}
		var real, fee float64
		var n float64
		if st != nil && st.Live.Fills > 0 {
			real, fee, n = float64(st.Live.Realized), float64(st.Live.FeeFailed), float64(st.Live.Fills)
		} else {
			real, fee, n = float64(sv.Real), float64(sv.Fees), float64(av.LiveN)
		}
		mean := 0.0
		if n > 0 {
			mean = (real - fee) / n / 1e6
		}
		trip := n >= after && mean < smean
		av.Stages = append(av.Stages, Stage{Text: fmt.Sprintf("stop: (realized − fees)/fill %+.1f mSOL · %.0f fills (< %.0f from %.0f)", mean, n, smean, after),
			Value: mean, Pass: !trip, NoBar: true, Wait: !trip && n < after})
		hrs, stx := key("sch_stop_hours", 2), key("sch_stop_tx", 110)
		var tbs []float64
		for _, f := range A.FillsInOrder() {
			if f.Kind != "sch" || f.Sess != int64(A.Sess) || float64(f.T) < b.NowNS-hrs*3.6e12 {
				continue
			}
			if f.HasTxBehind {
				tbs = append(tbs, float64(f.TxBehind))
			} else {
				tbs = append(tbs, math.Inf(1)) // a later slot than its crossing trade: above
			}
		}
		sort.Float64s(tbs)
		if len(tbs) > 0 {
			med := tbs[len(tbs)/2]
			ms := "a later slot"
			if !math.IsInf(med, 1) {
				ms = fmt.Sprintf("%.0f", med)
			}
			trip := len(tbs) >= 5 && med > stx
			av.Stages = append(av.Stages, Stage{Text: fmt.Sprintf("stop: median tx_behind %s · %d fills in %.0f h (> %.0f with ≥5)", ms, len(tbs), hrs, stx),
				Value: med, Pass: !trip, NoBar: true, Wait: !trip && len(tbs) < 5})
		} else {
			av.Stages = append(av.Stages, Stage{Text: fmt.Sprintf("stop: median tx_behind — no fills in %.0f h (> %.0f with ≥5)", hrs, stx),
				Pass: true, NoBar: true, Wait: true})
		}
	}
	av.Stages = append(av.Stages, s0...) // live: the stops first (a short screen keeps the first lines)
	// the budget / stop that sent it back, the hold, a refusal, the ledger
	switch {
	case S.Budget != "":
		w := "BUDGET REACHED"
		if sv.Stage1 {
			w = "STAGE-1 STOP"
		}
		t := w + ": " + S.Budget
		if S.BudgetWhat != "" {
			t += " · " + S.BudgetWhat
		}
		av.Notes = append(av.Notes, Note{Text: t + " → back to LOG (write log, then live)", Warn: true})
	case S.Held:
		av.Notes = append(av.Notes, Note{Text: "live HELD at log: the first read said live (write log, then live)", Warn: true})
	}
	if S.Refused != "" {
		av.Notes = append(av.Notes, Note{Text: "refused " + cut(S.Refused, 80), Warn: true})
	}
	if sv.Ledger != "" {
		av.Notes = append(av.Notes, Note{Text: sv.Ledger, Warn: sv.LedgerBad})
	}
}
