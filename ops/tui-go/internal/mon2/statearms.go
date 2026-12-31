package mon2

// THE ARMS THAT REPORT THEIR OWN STATE (dip87 MC3, dip90 BOUNCER and SEER, dip92 RECON, dip93 BOTH, dip100 SELLER). Their keys sit in
// parts of the engine's filter state that v1's control section does not read ("dip90_seer": {"sr1": "live", ..}), so before this file
// such an arm had no row until its first paper window or fill, and then one with the type "?". Now an arm has its row from the engine's
// first filter state on (live / log / off as it says), with no trade yet too; a journal without these records looks as before.
//
// BOTH and SELLER are on the NOW strip too (T2, RA, BOTH, SELLER); MC3, RECON and BOUNCER on ARMS only, until one of them is live.
//
// BOTH = SR1. dip93's arm BOTH runs under the engine's kind "sr1" (its fills, tries and realized money), while its paper windows are of
// kind "both"; the paper of kind "sr1" is SEER's own, the model alone over more windows, log only. So in a run with BOTH: kind "sr1" is
// the row BOTH, its paper is kind "both"'s, and SEER's own paper is one line on BOTH's card (in no total: its windows are no buys of
// BOTH's). A run from before dip93 (SEER alone, in log) keeps SEER's own row.
//
// SELLER ("sl1"): its paper is in its own sl1_* records (sl1_status each minute: the running numbers), never in the engine's paper
// status. sl1_status says "log" whatever the arm does: the mode is the filter state's. Its live buys are records of kind "sl1" like
// every pre-send arm's: v1's core counts them, the row shows them as real money, and the paper stays paper.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"strings"
)

// stParts: the filter state's part of each of these arms -> the arm's control key.
// mode = the key that holds its mode ("" = the control key itself); change = its object in a presend_live_ledger_mode record (markhor.go)
var stParts = []stPart{
	{part: "dip90_seer", key: "sr1"}, {part: "dip100_seller", key: "sl1"}, {part: "dip92_recon", key: "rec1"}, {part: "dip87_mc3", key: "mc3"}, {part: "dip90_bouncer", key: "bn1"},
	{part: "dip111_seller2", key: "sl3", mode: "sl3_mode", change: "dip111"}, {part: "dip115_markhor2_pools", key: poolKey, mode: "mk2_pools", change: "dip115p"},
	{part: "dip115_markhor2", key: "mk2", mode: "mk2_mode", change: "dip115"}, {part: "dip111_seller2", key: "sl2", change: "dip111"}, {part: "dip112_sweep", key: "sw1", change: "dip112"}}

type stPart struct{ part, key, mode, change string }

func (p stPart) modeKey() string {
	if p.mode != "" {
		return p.mode
	}
	return p.key
}

// stStatus: the arms' own minute records -> the control key.
var stStatus = map[string]string{"sr1_both_status": "sr1", "sr1_status": "sr1", "rec1_status": "rec1", "mc3_status": "mc3", "bn1_status": "bn1"}

// StArm: what the engine says of one of these arms (this session).
type StArm struct {
	Mode  string  // off | log | live
	Why   string  // why it is not live although asked ("" = nothing): "HELD: ..", "back to log: .."
	Hold  string  // BOTH: its model holds live back (sr1_model_state)
	Size  float64 // SOL
	K     float64 // tries a slot (0 = the run's)
	Fills float64 // live: this session's fills, failed tries' fees and realized SOL against the arm's limits
	Fees  float64
	Real  float64
	// the limits (0 = not said)
	MaxFills, FeeCap, LossCap float64
	// the buys of the last 24 hours and their limit, the most SOL out at once and what is out now (SELLER 3, MARKHOR POOLS)
	Day, DayCap, Out, OutCap float64
}

// StAcc: these arms' records.
type StAcc struct {
	Sess int                // the session of Arms
	Arms map[string]*StArm  // by control key
	Both bool               // "sr1" ran as BOTH (sticky: its fills are BOTH's)
	Sl   *SellerAcc         // SELLER's own records (nil = none)
	Own  map[string]*OwnAcc // the own notes of MARKHOR POOLS / CURVE, SELLER2, SWEEP (markhor.go)
	Pool *PoolAcc           // MARKHOR POOLS' real money (nil = none)
}

// SellerNums: one session's running numbers (sl1_status).
type SellerNums struct {
	Slots, Tried, Fills, Wins, Early int64
	Net, Cautious                    float64 // SOL, after the failed tries' fees
}

func (a SellerNums) plus(b SellerNums) SellerNums {
	return SellerNums{a.Slots + b.Slots, a.Tried + b.Tried, a.Fills + b.Fills, a.Wins + b.Wins, a.Early + b.Early, a.Net + b.Net, a.Cautious + b.Cautious}
}

// SellerAcc: SELLER's own records.
type SellerAcc struct {
	Sess      int
	Base, Cur SellerNums // the earlier sessions' last numbers, this session's
	Status    bool       // this session has numbers
	First     int64      // the first sl1 record with a number
	Coins     map[string]bool
	Bad       map[string]string // this session: a start file refused / the thread gone -> the engine's reason
	NoFiles   bool              // the newest status: the first model's files are not in
	NoSecond  bool              // the second's are not
	SaveBad   string
	Holes     int64
	HoleWhy   string
	Dropped   int64
	Forced    int64 // slots closed by our clock (the stream was late), of Closed
	Closed    int64
	Pts       []Pt
	Last      []PaperRec
}

func (S *SellerAcc) nums() SellerNums { return S.Base.plus(S.Cur) }

func (A *Acc) st() *StAcc {
	if A.St == nil {
		A.St = &StAcc{Sess: A.Sess, Arms: map[string]*StArm{}}
	}
	if A.St.Sess != A.Sess { // a restart: the new engine says its arms again
		A.St.Sess, A.St.Arms = A.Sess, map[string]*StArm{}
	}
	return A.St
}

func (S *StAcc) arm(k string) *StArm {
	a := S.Arms[k]
	if a == nil {
		a = &StArm{}
		S.Arms[k] = a
	}
	return a
}

func (A *Acc) seller() *SellerAcc {
	S := A.st()
	if S.Sl == nil {
		S.Sl = &SellerAcc{Sess: A.Sess, Coins: map[string]bool{}, Bad: map[string]string{}}
	}
	if s := S.Sl; s.Sess != A.Sess { // a restart: the arm counts from 0 again, the run goes on
		*s = SellerAcc{Sess: A.Sess, Base: s.nums(), First: s.First, Coins: s.Coins, Bad: map[string]string{}, Pts: s.Pts, Last: s.Last}
	}
	return S.Sl
}

// state: arm k as this session's engine says it (nil: it says nothing).
func (A *Acc) state(k string) *StArm {
	if A.St == nil || A.St.Sess != A.Sess {
		return nil
	}
	return A.St.Arms[k]
}

// hasBoth: the run's "sr1" is the arm BOTH.
func (A *Acc) hasBoth() bool { return A.St != nil && A.St.Both }

// canon: the row an engine kind counts under in this run (armCanon, and "sr1" = BOTH).
func (A *Acc) canon(k string) string {
	if k == "sr1" && A.hasBoth() {
		return "both"
	}
	return armCanon(k)
}

// stFeed: these arms' records (true = consumed).
func (A *Acc) stFeed(e string, line []byte) bool {
	switch e {
	case "presend_live_filter_state":
		A.stState(line)
		return false
	case "presend_live_ledger_mode":
		A.stChange(line)
		return false
	case "run_end":
		if bytes.Contains(line, []byte(`"dip100_seller"`)) {
			A.sellerEnd(line)
		}
		return false
	case "paper_window", "paper_status": // (left to paper70.go)
		if (A.St == nil || !A.St.Both) && (bytes.Contains(line, []byte(`"arm":"both"`)) || bytes.Contains(line, []byte(`"kind":"both"`))) {
			A.st().Both = true
		}
		return false
	case "sr1_both_status", "sr1_status", "rec1_status", "mc3_status", "bn1_status":
		k := stStatus[e]
		if e == "sr1_both_status" {
			A.st().Both = true
		}
		var m map[string]json.RawMessage
		if json.Unmarshal(line, &m) != nil {
			return true
		}
		A.seeT(tInt(m))
		a := A.st().arm(k)
		if s := rawS(m, "mode"); s != "" {
			a.Mode = strings.ToLower(s)
		}
		a.Why = budgetWhy(rawS(m, "budget"))
		if a.Why == "" && rawBool(m, "held") == P70OK {
			a.Why = "HELD at log: live was already asked at the start (write log, then live)"
		}
		if lv := rawObj(m["live"]); lv != nil {
			a.Fills, _ = rawF(lv, "fills")
			f, _ := rawF(lv, "fee_failed")
			r, _ := rawF(lv, "realized")
			a.Fees, a.Real = f/lamF, r/lamF
		}
		a.keys(k, rawObj(m["keys"]))
		return true
	case "sr1_model_state":
		var o struct {
			Hold string `json:"hold"`
			T    int64  `json:"t"`
		}
		if json.Unmarshal(line, &o) == nil {
			A.seeT(o.T)
			S := A.st()
			S.Both = true
			S.arm("sr1").Hold = o.Hold
		}
		return true
	case "sr1_budget", "rec1_budget", "mc3_budget", "bn1_budget", "sl1_budget":
		var o struct {
			Why string `json:"why"`
		}
		if json.Unmarshal(line, &o) == nil {
			a := A.st().arm(strings.TrimSuffix(e, "_budget"))
			a.Mode, a.Why = "log", budgetWhy(o.Why)
		}
		return true
	}
	if strings.HasPrefix(e, "sl1_") {
		return A.sellerFeed(e, line)
	}
	return A.ownFeed(e, line)
}

// keys: the arm's size, tries and limits (its hot keys: "<key>_size", ..).
func (a *StArm) keys(k string, m map[string]json.RawMessage) {
	if m == nil {
		return
	}
	set := func(to *float64, names ...string) {
		if x, ok := rawF(m, names...); ok {
			*to = x
		}
	}
	set(&a.Size, k+"_size", k+"_size_base", k+"_size_cap")
	set(&a.K, k+"_k")
	set(&a.MaxFills, k+"_max_fills", k+"_buys")
	set(&a.FeeCap, k+"_fee_cap", k+"_fees")
	set(&a.LossCap, k+"_loss_cap", k+"_loss")
	set(&a.DayCap, k+"_buys_day")
	set(&a.OutCap, k+"_out_cap")
}

// budgetWhy: "sr1_loss_cap" in words ("" = none).
func budgetWhy(s string) string {
	switch {
	case s == "":
		return ""
	case strings.HasSuffix(s, "_max_fills"):
		return "back to log: its fill limit is reached"
	case strings.HasSuffix(s, "_fee_cap"):
		return "back to log: its fee limit is reached"
	case strings.HasSuffix(s, "_loss_cap"):
		return "back to log: its loss limit is reached"
	case strings.HasSuffix(s, "_buys_day"):
		return "back to log: its buys of 24 hours are used"
	case strings.HasSuffix(s, "_sell_fail_max"):
		return "back to log: sales did not land"
	}
	return "back to log: " + strings.ReplaceAll(s, "_", " ")
}

// stState: the arms' parts of a filter state.
func (A *Acc) stState(line []byte) {
	var o struct {
		State map[string]json.RawMessage `json:"state"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	for _, p := range stParts {
		m := rawObj(o.State[p.part])
		if m == nil {
			continue
		}
		mode := strings.ToLower(rawS(m, p.modeKey()))
		if mode == "" {
			continue
		}
		S := A.st()
		a := S.arm(p.key)
		a.Mode = mode
		if mode == "live" {
			a.Why = ""
		}
		a.keys(p.key, m)
		if p.key == "sr1" && strings.ToLower(rawS(m, "sr1_need")) == "both" {
			S.Both = true
		}
	}
}

// ---------------------------------------------------------------------------------------------------------- SELLER's records

func (A *Acc) sellerFeed(e string, line []byte) bool {
	switch e {
	case "sl1_status":
		var m map[string]json.RawMessage
		if json.Unmarshal(line, &m) != nil {
			return true
		}
		t := tInt(m)
		A.seeT(t)
		A.seller().status(m, t)
		if a := A.st().arm("sl1"); a.Mode == "" { // (its "mode" is always "log": only when no filter state said it)
			a.Mode = strings.ToLower(rawS(m, "mode"))
		}
	case "sl1_arm":
		if !bytes.Contains(line, []byte(`"agree":true`)) && !bytes.Contains(line, []byte(`"agree": true`)) {
			return true
		}
		var o struct {
			Mint  string `json:"mint"`
			Agree bool   `json:"agree"`
		}
		if json.Unmarshal(line, &o) == nil && o.Agree && o.Mint != "" {
			A.seller().Coins[o.Mint] = true
		}
	case "sl1_would_fill":
		var o struct {
			T        int64   `json:"t"`
			Mint     string  `json:"mint"`
			Agree    bool    `json:"agree"`
			Counted  bool    `json:"counted"`
			Early    bool    `json:"early"`
			Plain    float64 `json:"plain"`
			Cautious float64 `json:"cautious"`
			Chain    struct {
				At json.RawMessage `json:"at"`
			} `json:"chain"`
		}
		if json.Unmarshal(line, &o) != nil || !o.Agree || !o.Counted || rawIsNull(o.Chain.At) {
			return true
		}
		A.seeT(o.T)
		why := "cautious " + fmtS(o.Cautious, 4)
		if o.Early {
			why += " · early: he sold a slot sooner"
		}
		S := A.seller()
		S.Last = append(S.Last, PaperRec{T: o.T, Mint: o.Mint, Pnl: o.Plain, Fill: true, Why: why})
		if len(S.Last) > 8 {
			S.Last = S.Last[len(S.Last)-8:]
		}
	case "sl1_file":
		var o struct {
			What string `json:"what"`
			OK   bool   `json:"ok"`
			Err  string `json:"err"`
			Path string `json:"path"`
			Why  string `json:"why"`
			Slot int64  `json:"slot"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		S := A.seller()
		switch {
		case o.What == "hole":
			S.Holes++
			S.HoleWhy = strings.ReplaceAll(o.Why, "_", " ")
		case o.What == "saved":
			S.SaveBad = ""
			if !o.OK {
				S.SaveBad = nz(o.Err, "no reason given")
			}
		case o.OK && o.What == "young":
			delete(S.Bad, "model")
			delete(S.Bad, "state")
			S.NoFiles = false
		case o.OK && o.What == "n89":
			delete(S.Bad, "model2")
			delete(S.Bad, "state2")
			S.NoSecond = false
		case !o.OK:
			S.Bad[o.What] = strings.TrimSpace(filepathBase(o.Path) + " " + bracket(o.Err))
		}
	case "sl1_live_status": // dip102: its live part, each minute (the numbers of its own caps: a restart of the engine keeps them)
		var o struct {
			On     bool   `json:"on"`
			Budget string `json:"budget"`
			Caps   struct {
				Fills    float64 `json:"fills"`
				Fees     float64 `json:"fees"`
				Realized float64 `json:"realized"`
			} `json:"caps"`
		}
		if json.Unmarshal(line, &o) != nil {
			return true
		}
		a := A.st().arm("sl1")
		if o.On {
			a.Mode = "live"
		}
		a.Why = budgetWhy(o.Budget)
		a.Fills, a.Fees, a.Real = o.Caps.Fills, o.Caps.Fees/lamF, o.Caps.Realized/lamF
	}
	return true
}

func nz(s, d string) string {
	if s == "" {
		return d
	}
	return s
}

func bracket(s string) string {
	if s == "" {
		return ""
	}
	return "(" + s + ")"
}

// status: the arm's running numbers (an sl1_status, run_end's dip100_seller).
func (S *SellerAcc) status(m map[string]json.RawMessage, t int64) {
	n := func(o map[string]json.RawMessage, k string) int64 { x, _ := rawF(o, k); return int64(x) }
	f := func(o map[string]json.RawMessage, k string) float64 { x, _ := rawF(o, k); return x }
	S.Status = true
	if S.First == 0 {
		S.First = t
	}
	S.Dropped = n(m, "tap_drop") + n(rawObj(m["tries"]), "feed_dropped")
	S.Holes = max(S.Holes, n(m, "holes"))
	S.Forced, S.Closed = n(m, "forced"), n(m, "closed")
	S.NoFiles = rawObj(m["young"]) == nil
	S.NoSecond = !S.NoFiles && rawObj(m["n89"]) == nil
	if ar := rawObj(m["arms"]); ar != nil {
		S.Cur.Slots = n(ar, "agree")
	}
	if p := rawObj(m["paper"]); p != nil {
		S.Cur = SellerNums{Slots: S.Cur.Slots, Tried: n(p, "slots"), Fills: n(p, "fills"), Wins: n(p, "wins"), Early: n(p, "early"), Net: f(p, "net"), Cautious: f(p, "net_cautious")}
	}
	if v := S.nums().Net; t > 0 && (len(S.Pts) == 0 || S.Pts[len(S.Pts)-1].V != v) {
		S.Pts = thin(append(S.Pts, Pt{t, v}))
	}
}

// sellerEnd: run_end's "dip100_seller" (at the top or under "presend_live"): the arm's last numbers.
func (A *Acc) sellerEnd(line []byte) {
	var o struct {
		T  int64                      `json:"t"`
		S  map[string]json.RawMessage `json:"dip100_seller"`
		PL struct {
			S map[string]json.RawMessage `json:"dip100_seller"`
		} `json:"presend_live"`
	}
	json.Unmarshal(line, &o)
	m := o.S
	if m == nil {
		m = o.PL.S
	}
	if m != nil && !rawIsNull(m["closed"]) {
		A.seller().status(m, o.T)
	}
}

// trouble: what is wrong with SELLER, in plain words, the worst first (stop = nothing is scored or bought any more; the rest: its
// numbers miss something).
func (S *SellerAcc) trouble() (stop, note []string) {
	for _, k := range sortedKeys(S.Bad) {
		why := S.Bad[k]
		switch k {
		case "model", "state":
			stop = append(stop, "start file refused, nothing is scored: "+why)
		case "model2", "state2":
			stop = append(stop, "start file refused, nothing is bought: "+why)
		case "thread died":
			stop = append(stop, "its thread died: the arm is off for this run")
		case "no thread":
			stop = append(stop, strings.TrimSpace("its thread did not start: the arm is off for this run "+why))
		default:
			stop = append(stop, strings.TrimSpace(k+" "+why))
		}
	}
	if len(stop) == 0 && S.Status {
		switch {
		case S.NoFiles:
			note = append(note, "start files not loaded: nothing is scored")
		case S.NoSecond:
			note = append(note, "second model not loaded: nothing is bought")
		}
	}
	if S.Holes > 0 {
		s := fmt.Sprintf("the stream had %d hole%s", S.Holes, plural(S.Holes))
		if S.HoleWhy != "" {
			s += " (last: " + S.HoleWhy + ")"
		}
		note = append(note, s+": the coins it followed were forgotten")
	}
	if S.Dropped > 0 {
		note = append(note, fmt.Sprintf("%d stream records dropped", S.Dropped))
	}
	if S.Closed >= 1000 && S.Forced*50 > S.Closed {
		note = append(note, fmt.Sprintf("the stream was late for %d of %d slots", S.Forced, S.Closed))
	}
	if S.SaveBad != "" {
		note = append(note, "its records were not written: "+S.SaveBad)
	}
	return stop, note
}

func plural(n int64) string {
	if n == 1 {
		return ""
	}
	return "s"
}

// ---------------------------------------------------------------------------------------------------------- the board

// SellerView: SELLER's card (its own paper).
type SellerView struct {
	Coins    int      `json:"coins"` // coins both models armed
	Slots    int64    `json:"slots"` // coin-slots
	Fills    int64    `json:"fills"`
	Wins     int64    `json:"wins"`
	Early    int64    `json:"early"` // buys where he sold one slot sooner than the models said
	Net      float64  `json:"net"`
	Cautious float64  `json:"net_cautious"`
	Has      bool     `json:"has"` // it has numbers
	Stop     []string `json:"stop,omitempty"`
	Note     []string `json:"note,omitempty"`
}

func (A *Acc) sellerView() *SellerView {
	if A.St == nil || A.St.Sl == nil {
		return nil
	}
	S := A.St.Sl
	n := S.nums()
	x := &SellerView{Coins: len(S.Coins), Slots: n.Slots, Fills: n.Fills, Wins: n.Wins, Early: n.Early, Net: n.Net, Cautious: n.Cautious, Has: S.Status || n != (SellerNums{})}
	if S.Sess == A.Sess {
		x.Stop, x.Note = S.trouble()
	}
	return x
}

// rowKey: an arm's row key from its control key.
func (A *Acc) rowKey(ctl string) string {
	if ctl == "sr1" {
		return A.canon("sr1")
	}
	return ctl
}

// stModes: these arms' modes next to the control section's (ctlModes).
func (A *Acc) stModes(modes map[string]string) {
	for _, p := range stParts {
		if a := A.state(p.key); a != nil && a.Mode != "" {
			modes[p.key] = a.Mode
		}
	}
}

// StateArm: a row key of this file's arms (BOTH, SELLER, SEER, RECON, MC3, BOUNCER).
func StateArm(k string) bool {
	for _, p := range stParts {
		if k == p.key {
			return true
		}
	}
	return k == "both"
}

// stStrip: the arms of this file that stand on the NOW strip whatever their mode (when not off).
func stStrip(k string) bool { return k == "both" || k == "sl1" || k == poolKey }

// stRows: the rows of these arms on the strip and ARMS: BOTH and SELLER in log or live (off: the strip's "off" list, a row on ARMS),
// any of them live, any with money or paper in this run.
func (b *Board) stRows(A *Acc, rows map[string]*ArmRow, get func(string) *ArmRow) {
	for _, p := range stParts {
		k := A.rowKey(p.key)
		a := A.state(p.key)
		mode := "OFF"
		if a != nil {
			mode = normMode(a.Mode)
		}
		sv := (*SellerView)(nil)
		if k == "sl1" {
			sv = A.sellerView()
		}
		if k == poolKey && mode == "OFF" && !A.poolOf().has() && A.ownOf(k) == nil { // a run before dip115
			continue
		}
		if rows[k] == nil && !((k == poolKey && A.poolOf().has()) || mode == "LIVE" || (stStrip(k) && mode != "OFF") || (sv != nil && sv.Has)) {
			continue
		}
		r := get(k)
		if k == poolKey {
			A.poolRow(r)
		}
		live := r.Mode == "LIVE"
		if a != nil {
			live = mode == "LIVE"
			if live || r.Mode != "LIVE" || r.Fills == 0 { // (live fills and now in log / off: arms() says "back to log after N live fills")
				r.Mode = mode
			}
		}
		if live {
			r.HasLive = true // live with no fill yet: 0, as T2 and RA
		}
		switch {
		case sv != nil && sv.Has:
			r.Would, r.HasWould, r.Paper, r.HasPaper = sv.Fills, true, sv.Net, true
			r.PaperWhy = paperRule(k)
		case ownKey(k):
			A.ownRow(r)
		case k == "both":
			if v := b.p70View(k, A, live); v != nil && v.HasPaper && !v.Unsupported() {
				r.Paper, r.HasPaper, r.PaperWhy = v.Paper, true, paperRule(k)
				if v.HasWould {
					r.Would, r.HasWould = int64(math.Round(v.Would)), true
				}
			}
		}
	}
}

// stStatusOf: why the arm is not doing what it was asked ("" = nothing).
func (A *Acc) stStatusOf(ctl string) string {
	a := A.state(ctl)
	if a == nil {
		return ""
	}
	if a.Why != "" && normMode(a.Mode) != "LIVE" {
		return a.Why
	}
	if h := a.Hold; h != "" && h != "loading" && normMode(a.Mode) == "LIVE" {
		why := map[string]string{"model_old": "its model is too old", "model_no_date": "its model has no date", "no_tables": "its tables are empty"}[h]
		return "HELD, it acts as log: " + nz(why, strings.ReplaceAll(h, "_", " "))
	}
	return ""
}

// stOnly: the ARMS rows of these arms that are not on the strip (MC3, RECON, BOUNCER, SEER alone; BOTH / SELLER when off).
func (b *Board) stOnly(A *Acc) []ArmRow {
	have := map[string]bool{}
	for _, r := range b.Arms {
		have[r.Key] = true
	}
	var out []ArmRow
	for _, p := range stParts {
		a, k := A.state(p.key), A.rowKey(p.key)
		if a == nil || a.Mode == "" || have[k] {
			continue
		}
		r := ArmRow{Key: k, Name: armName(k), Desc: armDesc[k], Type: ArmType(k), Mode: normMode(a.Mode), Status: A.stStatusOf(p.key)}
		if ownKey(k) && A.ownRow(&r) && r.Mode != "OFF" {
			r.Count = fmt.Sprintf("%d would", r.Would)
		}
		out = append(out, r)
	}
	return out
}

// ctlOf: the state arm's control key of a row ("" = the row is none of these arms).
func ctlOf(k string) string {
	k = ctlKey(k)
	for _, p := range stParts {
		if p.key == k {
			return k
		}
	}
	return ""
}

// stView: what these arms' ARMS views get on top of the common shape: the setup, the limits when live, SELLER's own paper, BOTH's
// line about SEER's.
func (b *Board) stView(av *ArmView, A *Acc) {
	ctl := ctlOf(av.Key)
	if ctl == "" {
		return
	}
	if a := A.state(ctl); a != nil {
		var parts []string
		if a.Size > 0 {
			parts = append(parts, fmt.Sprintf("%.2f ◎", a.Size))
		}
		if a.K > 0 {
			parts = append(parts, fmt.Sprintf("%.0f tries/slot", a.K))
		}
		av.Setup = strings.Join(parts, " · ")
		if normMode(a.Mode) == "LIVE" || (av.HasLive && a.DayCap > 0) { // (SELLER 3, MARKHOR POOLS: in log too once they traded: what sent them back)
			if a.MaxFills > 0 {
				av.Budgets = append(av.Budgets, Budget{"fills", a.Fills, a.MaxFills, ""})
			}
			if a.FeeCap > 0 {
				av.Budgets = append(av.Budgets, Budget{"fees", a.Fees, a.FeeCap, "◎"})
			}
			if a.LossCap > 0 {
				av.Budgets = append(av.Budgets, Budget{"loss", math.Max(0, -a.Real), a.LossCap, "◎"})
			}
			if a.DayCap > 0 {
				av.Budgets = append(av.Budgets, Budget{"buys in 24 h", a.Day, a.DayCap, ""})
			}
			if a.OutCap > 0 {
				av.Budgets = append(av.Budgets, Budget{"most out at once", a.Out, a.OutCap, "◎"})
			}
		}
	}
	if av.Empty != "" { // the arm's row is there before its first record: it is not waiting for a restart
		switch {
		case av.Mode == "OFF":
			av.Empty = "off in this run"
		case av.Key == "sl1":
			av.Empty = sellerWait
		default:
			av.Empty = "in log, no paper window yet: its numbers start with the first one"
		}
	}
	if ownKey(av.Key) {
		b.ownArm(av, A)
	}
	switch av.Key {
	case "both":
		if v := b.p70View("sr1", A, false); v != nil && v.HasPaper && !v.Unsupported() {
			av.Notes = append(av.Notes, Note{Text: fmt.Sprintf("SEER, the model alone (log, more windows): paper %s ◎, not in this row or TOTAL", fmtS(v.Paper, 3))})
		}
	case "sl1":
		b.sellerArm(av, A)
	}
}

// sellerArm: SELLER's view: its card, its paper as the arm's paper (old and new paper alike: it has only its own).
func (b *Board) sellerArm(av *ArmView, A *Acc) {
	x := A.sellerView()
	if x == nil {
		return
	}
	S := A.St.Sl
	av.Seller = x
	for _, s := range append(append([]string(nil), x.Stop...), x.Note...) {
		av.Notes = append(av.Notes, Note{Text: s, Warn: true})
	}
	if !x.Has {
		return
	}
	av.Empty = ""
	av.PaperN, av.PFills, av.PWins = x.Slots, x.Fills, x.Wins
	av.PaperPts = append([]Pt(nil), S.Pts...)
	perH := 0.0
	if h := (b.NowNS - float64(S.First)) / 3600e9; h > 0.05 {
		perH = x.Net / h
	}
	av.PPerH = perH
	if av.LiveN == 0 && S.First > 0 {
		av.Since = S.First
	}
	var rec []Recent
	for i := len(S.Last) - 1; i >= 0; i-- {
		r := S.Last[i]
		rec = append(rec, Recent{T: r.T, Mint: r.Mint, Sol: r.Pnl, Why: r.Why})
	}
	if len(av.Recent) == 0 {
		av.Recent = rec
	}
	if b.P70 == nil {
		return
	}
	mode := "log"
	if av.Mode == "LIVE" || av.Mode == "PROBE" {
		mode = "live"
	}
	av.P70 = &P70View{P70Arm: P70Arm{Name: av.Name, Kind: av.Key, Mode: mode, Windows: x.Slots, Would: float64(x.Fills), HasWould: true, Paper: x.Net, HasPaper: true},
		Own: true, Pts: av.PaperPts, PerH: perH, Recent: rec}
}

const sellerWait = "no numbers yet: the first come a minute after the start"

// sellerLine: the OTHER tab's SELLER block (nil: the run has nothing of it).
func (b *Board) sellerLine(A *Acc) *SideLine {
	a, x := A.state("sl1"), A.sellerView()
	if a == nil && x == nil {
		return nil
	}
	var row *ArmRow
	for i := range b.Arms {
		if b.Arms[i].Key == "sl1" {
			row = &b.Arms[i]
		}
	}
	mode := "OFF"
	switch {
	case row != nil:
		mode = row.Mode
	case a != nil:
		mode = normMode(a.Mode)
	}
	l := &SideLine{Name: "SELLER", Text: mode}
	switch {
	case row != nil && row.HasLive:
		l.Text += fmt.Sprintf(" · real buys %d, won %d, net %s ◎ (in NET)", row.Fills, row.Wins, fmtS(float64(row.Live)/lamF, 4))
	case mode == "LOG":
		l.Text += " · paper only, never in NET"
	}
	if row != nil && row.Status != "" {
		l.More = append(l.More, SideText{row.Status, "warn"})
	}
	switch {
	case x != nil && x.Has:
		l.More = append(l.More, SideText{Text: fmt.Sprintf("both models armed %d coin%s (%d slots)", x.Coins, plural(int64(x.Coins)), x.Slots)},
			SideText{Text: fmt.Sprintf("paper buys %d, won %d, early %d", x.Fills, x.Wins, x.Early)},
			SideText{Text: fmt.Sprintf("paper net %s ◎ plain / %s ◎ cautious", fmtS(x.Net, 4), fmtS(x.Cautious, 4))})
	case mode != "OFF":
		l.More = append(l.More, SideText{Text: sellerWait})
	}
	if x != nil {
		for _, s := range append(append([]string(nil), x.Stop...), x.Note...) {
			l.More = append(l.More, SideText{s, "warn"})
		}
	}
	return l
}

// stTags: the trade type tags of this run's kinds (TagAlias, and these arms' names in place of their engine kinds).
func (A *Acc) stTags() map[string]string {
	if A.St == nil {
		return TagAlias
	}
	m := map[string]string{"SL1": "SELLER", "REC1": "RECON", "BN1": "BOUNCER", "SL2": "SELLER2", "SL3": "SELLER 3", "SW1": "SWEEP", "MK2": "MARKHOR CURVE", "MK2P": "MARKHOR POOLS"}
	if A.hasBoth() {
		m["SR1"] = "BOTH"
	}
	for k, v := range TagAlias {
		m[k] = v
	}
	return m
}
