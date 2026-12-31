package mon2

// The board: every number the v2 screens show, built from one v1 view (core.BuildView: NET, the trades, the Filters
// table, the arm sections, the lanes) and v2's accumulator. Plain data (JSON for the tests and --snapshot --json);
// the UI (internal/ui2) only formats it.

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"sort"
	"strings"
	"time"

	"dipmon/internal/core"
)

const lamF = 1e9

// Need: one NEEDS YOU line.
type Need struct {
	Sev  string `json:"sev"` // "bad" | "warn"
	Text string `json:"text"`
}

// ArmRow: one row of the ARMS board.
type ArmRow struct {
	Key      string  `json:"key"`
	Name     string  `json:"name"`
	Desc     string  `json:"desc,omitempty"`
	Type     string  `json:"type"` // P pre-send | R reactive | F filter | ? (armType)
	Mode     string  `json:"mode"` // LIVE | LOG | OFF | PROBE
	Fills    int64   `json:"fills"`
	Wins     int64   `json:"wins"`
	Would    int64   `json:"would"`
	HasWould bool    `json:"has_would"`
	Count    string  `json:"count"` // the counts cell as text ("10 fills 5W", "12 would")
	Live     int64   `json:"live"`  // lamports
	HasLive  bool    `json:"has_live"`
	Paper    float64 `json:"paper"` // SOL
	HasPaper bool    `json:"has_paper"`
	PaperWhy string  `json:"paper_why,omitempty"` // how the paper number is made
	Status   string  `json:"status,omitempty"`
	order    int
}

// TradeRow: one closed / open position with its detail.
type TradeRow struct {
	ID       int          `json:"id"`
	T        int64        `json:"t"`
	Kind     string       `json:"kind"`
	Arm      string       `json:"arm"` // the arm key (t2, rearm, pf1, ...; reg = an old run's regular buy)
	Mint     string       `json:"mint"`
	Pnl      int64        `json:"pnl"`
	HasPnl   bool         `json:"has_pnl"`
	Pct      float64      `json:"pct"`
	Spend    int64        `json:"spend"`
	Lane     string       `json:"lane"`
	Path     string       `json:"path"`
	TxBehind int64        `json:"tx_behind"`
	HasTx    bool         `json:"has_tx"`
	Whale    string       `json:"whale,omitempty"`
	WhN      int64        `json:"wh_n"`
	WhSum    float64      `json:"wh_sum"`
	HasWh    bool         `json:"has_wh"`
	Why      string       `json:"why"`
	Alert    bool         `json:"alert"`
	Exit     string       `json:"exit,omitempty"`
	Bought   float64      `json:"bought"` // SOL others bought during our hold (tape; else flow)
	Sold     float64      `json:"sold"`
	Burst    int          `json:"burst"` // sellers in the largest run of sells with no buy between
	BurstSol float64      `json:"burst_sol"`
	HasFlow  bool         `json:"has_flow"`
	Flags    []string     `json:"flags,omitempty"` // the filters that flagged it (v2 names)
	Detail   []DetailLine `json:"detail"`
	// dip70: the window's paper_pair (the new paper of the same window)
	PaperE    float64 `json:"paper_e,omitempty"` // its expected net (SOL)
	PaperF    float64 `json:"paper_f,omitempty"` // its fill chance
	PaperC    float64 `json:"paper_c,omitempty"` // its net if filled (SOL)
	HasPaperC bool    `json:"has_paper_c,omitempty"`
	HasPaperE bool    `json:"has_paper_e,omitempty"`
	// MARKHOR POOLS: a position of the pools' own book (in the list, not in NET); its held slots
	Pool bool  `json:"pool,omitempty"`
	Held int64 `json:"held,omitempty"`
}

// DetailLine: a label and its text (the DETAIL pane).
type DetailLine struct {
	Label string `json:"label"`
	Text  string `json:"text"`
}

// FiltRow: one filter line.
type FiltRow struct {
	Key     string  `json:"key"`
	Name    string  `json:"name"`
	Live    bool    `json:"live"`
	Blocked int     `json:"blocked"`
	Saved   float64 `json:"saved"` // SOL; + = saved money
	HasSave bool    `json:"has_save"`
	Src     string  `json:"src"` // cal | paper | real | "" (no value)
	Note    string  `json:"note,omitempty"`
	Verdict string  `json:"verdict"` // earning | neutral | costing | none
	// the blocks that would have won / lost (calibrated for a calibrated LIVE row; real fills for LOG)
	WinN    int     `json:"win_n"`
	WinSol  float64 `json:"win_sol"`
	LoseN   int     `json:"lose_n"`
	LoseSol float64 `json:"lose_sol"`
}

// FiltBoard: the FILTERS tab.
type FiltBoard struct {
	Live, Log   []FiltRow
	Quiet       []string `json:"quiet"` // filters with nothing blocked (one line)
	LiveTot     float64  `json:"live_total"`
	LiveTotSrc  string   `json:"live_total_src"`
	LiveBlocked int      `json:"live_blocked"`
	LogTot      float64  `json:"log_total"`
	LogBlocked  int      `json:"log_blocked"`
	Blocklist   string   `json:"blocklist"`
	RearmSkips  int64    `json:"rearm_skips"`
	LiveWinN    int      `json:"live_win_n"`
	LiveWinSol  float64  `json:"live_win_sol"`
	LiveLoseN   int      `json:"live_lose_n"`
	LiveLoseSol float64  `json:"live_lose_sol"`
	LogWinN     int      `json:"log_win_n"`
	LogWinSol   float64  `json:"log_win_sol"`
	LogLoseN    int      `json:"log_lose_n"`
	LogLoseSol  float64  `json:"log_lose_sol"`
}

// LaneRow: one send path.
type LaneRow struct {
	Lane     string  `json:"lane"`
	Tries    int64   `json:"tries"`
	Landed   float64 `json:"landed"` // share of tries seen landing (0..1); -1 = unknown
	TxBehind float64 `json:"tx_behind"`
	HasTx    bool    `json:"has_tx"`
	Fills    int64   `json:"fills"`
	Pnl      int64   `json:"pnl"`
	Alert    bool    `json:"alert"`
}

// SideLine: one OTHER-tab line (FRA, FLASH, PAYOUT, PRELOADS).
type SideLine struct {
	Name string `json:"name"`
	Text string `json:"text"`
	Sev  string `json:"sev,omitempty"` // "" | warn | bad
	// a block of more lines under it (SELLER)
	More []SideText `json:"more,omitempty"`
}

// SideText: one more line of an OTHER block.
type SideText struct {
	Text string `json:"text"`
	Sev  string `json:"sev,omitempty"`
}

// Board: the five screens' data.
type Board struct {
	Region  string  `json:"region"`
	Run     int     `json:"run"`
	HasRun  bool    `json:"has_run"`
	Build   string  `json:"build"`
	Status  string  `json:"status"`
	Running bool    `json:"running"`
	Up      float64 `json:"up"`
	HasUp   bool    `json:"has_up"`
	NowNS   float64 `json:"now_ns"`
	Price   float64 `json:"price"`
	NET     int64   `json:"net"`
	// MARKHOR POOLS' result (its own book) and NET with it; only in a run with pool trades (markhor.go)
	HasPools  bool    `json:"has_pools,omitempty"`
	Pools     int64   `json:"pools_net,omitempty"`
	WithPools int64   `json:"net_with_pools,omitempty"`
	PerHour   float64 `json:"per_hour"`
	HasPerHr  bool    `json:"has_per_hour"`
	Wins      int     `json:"wins"`
	Closed    int     `json:"closed"`
	Open      int     `json:"open"`
	Normal    float64 `json:"normal"` // the previous runs' win rate (0..1)
	NormalN   int     `json:"normal_n"`
	HasNorm   bool    `json:"has_normal"`
	Market    string  `json:"market"` // ok | weak | quiet
	MktNote   string  `json:"market_note"`
	KillDist  int64   `json:"kill_dist"`
	HasKill   bool    `json:"has_kill"`
	KillSrc   string  `json:"kill_src"`
	LockDist  int64   `json:"lock_dist"`
	HasLock   bool    `json:"has_lock"`
	LockFire  bool    `json:"lock_fired"`
	Peak      int64   `json:"peak"`
	HasPeak   bool    `json:"has_peak"`
	// the engine's own reading (its newest "lock: peak .., floor .., run PnL .." line): the wallet's
	EngLock  bool       `json:"engine_lock,omitempty"`
	EngPeak  int64      `json:"engine_peak,omitempty"`
	Floor    int64      `json:"lock_floor,omitempty"`
	EngPnL   int64      `json:"engine_run_pnl,omitempty"`
	Needs    []Need     `json:"needs"`
	Arms     []ArmRow   `json:"arms"`
	ArmsOff  []string   `json:"arms_off"`
	Trades   []TradeRow `json:"trades"` // newest first
	Filters  FiltBoard  `json:"filters"`
	Lanes    []LaneRow  `json:"lanes"`
	Side     []SideLine `json:"side"`
	ArmViews []ArmView  `json:"arm_views"`         // the ARMS tab
	P70      *Paper70   `json:"paper70,omitempty"` // dip70's paper: the model, the status, the drift alarms (paper70.go)
	// the trade type tags of this run ("PF1" -> "PF2"; "SR1" -> "BOTH": statearms.go)
	Tags map[string]string `json:"-"`
}

// Extras: the inputs that are not in the run's files.
type Extras struct {
	Normal    float64 // the previous runs' win rate (0..1)
	NormalN   int     // their trades
	HasNormal bool
	FRA       *Acc      // an FRA journal's accumulator (--fra-file)
	FRAName   string    // its file
	RA        *RAShadow // the observatory's re-arm shadow (<run>.obs.jsonl): the RA paper on ARMS
	Flash     string    // --flash-file: path of a FLASH probe journal / report
	Payout    string    // --payout-log
	Blocklist string    // the blocklist file (default: the run_start's path when readable)
	NowS      float64
}

// Build: the board of a loaded run.
func Build(ctx *core.Ctx, v *core.View, A *Acc, X Extras) *Board {
	b := &Board{Region: v.Region, Run: v.Run, HasRun: v.HasRun, Build: v.Build, Status: v.Status, Running: v.Running,
		Up: v.Elapsed, HasUp: v.HasElapsed, NowNS: v.NowNS(), Price: v.Price, NET: v.Total, PerHour: v.PerHour, HasPerHr: v.HasPerHour}
	if A == nil {
		A = NewAcc()
	}
	b.Tags = A.stTags()
	b.poolMoney(A)
	b.trades(v, A)
	b.money(v, A)
	b.Normal, b.NormalN, b.HasNorm = X.Normal, X.NormalN, X.HasNormal
	b.market()
	b.arms(v, A)
	b.filters(v, A, X)
	b.lanes(v, A)
	b.paper70(A)
	b.side(v, A, X)
	b.needs(v, A)
	b.poolTrades(A) // (after the counts, the market line and the lanes: those are NET's)
	b.armViews(v, A, X)
	return b
}

// JSON: the board as indented JSON (tests, --snapshot --json).
func (b *Board) JSON() string {
	out, _ := json.MarshalIndent(b, "", " ")
	return string(out)
}

// ---------------------------------------------------------------------------------------------------------- money

func (b *Board) money(v *core.View, A *Acc) {
	peak := int64(0)
	has := false
	for _, x := range v.Series {
		if !has || x > peak {
			peak, has = x, true
		}
	}
	if !has || v.Total > peak {
		peak, has = v.Total, true
	}
	if p, ok := A.poolPeak(v.Series, v.SeriesM0); ok { // the kill switch and the lock read the wallet: the pools' money is in it
		peak, has = max(p, b.WithPools), true
	}
	b.Peak, b.HasPeak = peak, has && len(v.Trades) > 0
	// kill switch: the engine's level from its log when there is one, else the run_start limit (start balance - kill)
	if v.HasKillDist {
		b.KillDist, b.HasKill, b.KillSrc = v.KillDist, true, "engine"
	} else if k := killOf(v, A); k > 0 {
		b.KillDist, b.HasKill, b.KillSrc = v.Total+b.Pools+k, true, "limit"
	}
	// profit lock: the engine's (its status line / our P&L line) when its log has the lock; else run_start's limit
	if v.Lock.On {
		b.LockDist, b.HasLock, b.LockFire = v.Lock.Dist, true, v.Lock.Fired
		b.Floor = v.Lock.Floor
		if v.Lock.Engine {
			b.EngLock, b.EngPeak, b.EngPnL = true, v.Lock.Peak, v.Lock.PnL
			if b.HasPools {
				b.Peak = v.Lock.Peak
			}
		}
	} else if A.HasLock {
		capL := killOf(v, A)
		fl := core.LockFloor(max(peak, 0), int64(math.Round(A.LockMin*lamF)), A.LockF, capL, capL > 0)
		b.LockDist, b.HasLock = v.Total+b.Pools-fl, true
		b.Floor = fl
	}
}

func killOf(v *core.View, A *Acc) int64 {
	if A.KillSw > 0 {
		return A.KillSw
	}
	if v.LossCapN.Truthy() {
		return v.LossCapN.Int()
	}
	return A.LossCap
}

func (b *Board) market() {
	b.Market = ""
	now := b.NowNS
	var n, w int
	for _, t := range b.Trades {
		if !t.HasPnl || float64(t.T) < now-3600e9 {
			continue
		}
		n++
		if t.Pnl > 0 {
			w++
		}
	}
	if b.Closed == 0 {
		return
	}
	norm := 0.5
	if b.HasNorm {
		norm = b.Normal
	}
	switch {
	case n < 3:
		b.Market, b.MktNote = "quiet", fmt.Sprintf("%d trades in the last hour", n)
	case float64(w)/float64(n) < norm-0.15:
		b.Market, b.MktNote = "weak", fmt.Sprintf("last hour %d of %d won", w, n)
	default:
		b.Market, b.MktNote = "ok", fmt.Sprintf("last hour %d of %d won", w, n)
	}
}

// ---------------------------------------------------------------------------------------------------------- arms

// armOrder: the arms' order on ARMS (before live / paper sort them). CROWDEXIT is a filter, not an arm: the FILTERS tab shows it
// (same records), ARMS no more. "reg" = the regular (M2) buys (regular.go), "lc" = dip71's LEADCOPY, "gdp" = dip70a's GD-P (paper only).
// "pf2" = PF1 and PF2 as ONE row named PF2 (owner 8 Dec ~10:10 PM PKT: "Keep the PF2 references"; armCanon).
// "both" = dip93's BOTH (the engine's kind "sr1"), "sl1" = dip100's SELLER (statearms.go).
var armOrder = []string{"t2", "rearm", poolKey, "sl3", "mk2", "both", "sl1", "sl2", "sw1", "sch", "gd", "gdp", "hm1", "mh1", "lr1", "devx", "split", "bt1", "bt2", "predl7", "pd7v4", "pd7v6", "wf1", "pf2",
	"mc1", "lc", "reg", "mh3"}

// armCanon: the ARMS row an engine arm kind counts under. PF1 and PF2 are one arm (PF2 = PF1's engine path on the lean profile: the
// control keys stay "pf1*", the records' kind "pf1", the lines "PF1 ...", a lean_only window's "PF2 WINDOW END"; dip70a's paper
// names a lean window "pf2", every other one "pf1"): the owner wants ONE row named PF2, fed by both kinds (an old run whose PF1 ran on
// base shows under PF2 too). Every other kind is its own row.
func armCanon(k string) string {
	if k == "pf1" {
		return "pf2"
	}
	return k
}

// TagAlias: v1's trade type tags as dipmon v2 shows them (TRADES' type column, NOW's last trades: "PF1" reads "PF2"; armCanon).
var TagAlias = map[string]string{"PF1": "PF2"}

func tagAlias(s string) string { return tagOf(TagAlias, s) }

func tagOf(tags map[string]string, s string) string {
	if a, ok := tags[s]; ok {
		return a
	}
	return s
}

var armDesc = map[string]string{"rearm": "re-arm", "gd": "grad-dump", "gdp": "grad-dump pre-sent", "mh1": "mayhem", "lr1": "launch-rush", "devx": "dev exit",
	"split": "split sell", "bt1": "busy token", "bt2": "busy token", "predl7": "pre-dump", "pd7v4": "pre-dump v4", "pd7v6": "pre-dump v6", "wf1": "wallet follow",
	"pf2": "payer first", "mc1": "mcmc-copy", "mh3": "FRA", "hm1": "holder model", "crowdexit": "crowd exit", "sch": "scheduled dumper",
	"reg": "regular buy", "lc": "leadcopy", "both": "model + rivals", "sl1": "big holder sells", "rec1": "good rivals' tries", "mc3": "mcmc-copy, retrained",
	"bn1": "dump rebounds", "sr1": "the model alone", poolKey: "behind a sale, in a pool", "mk2": "behind a sale, on the curve", "sl2": "SELLER, model 2", "sl3": "SELLER, model 3", "sw1": "repeat sellers"}

// armType: each arm's type, read from the engine's source (never a guess: a kind not here shows "?").
//
//	P  pre-send: our tries are signed / sent BEFORE the trigger trade we profit from is seen (pre-send windows, carpets, waiting limits)
//	R  reactive: we send only AFTER seeing the trigger on the feed
//	F  a filter on other arms' tries / fills, not an arm
//
// The proofs (/home/it/sniper-dip70a unless named; sendctl.rs:66 "regular and lr1 take reactive profiles; every other arm pre-send ones").
// A new arm: one line here.
var armType = map[string]string{
	"t2":     "P", // src/presend_live.rs:1-2 "PRE-SEND LIVE ... the study's pre-sent conditional buy (trigger T2 "whale buy")"
	"rearm":  "P", // snipe_engine/psrearm.rs:3 "(the observatory's rule R0) as live pre-send windows"
	"sch":    "P", // snipe_engine/ps69_sch.rs:2 "SCH, the SCHEDULED-DUMPER pre-send arm"
	"gd":     "R", // snipe_engine/gd67.rs:7-10 one buy on a fleet wallet's pool SELL; src/paper_arms.rs:182 "GD-R ... is REACTIVE: it sends after his pool sell"
	"gdp":    "P", // src/paper_arms.rs:171 "GD-P (GRAD-DUMP pre-sent ...)": limit tries on the pool from its first trade (paper only)
	"hm1":    "P", // snipe_engine/pshm1.rs:3 "ONE MORE ARM KIND ON THE PD7 MACHINERY" (PD7's pre-send windows, k tries per armed slot)
	"mh1":    "P", // snipe_engine/ps55_mh1.rs:2,11 "the Mayhem pre-send rule ... arms a pre-send window"
	"lr1":    "R", // snipe_engine/lr1ctl.rs:2 "a REACTIVE buy ... right after an executed sniper buy"; src/paper_arms.rs:181
	"devx":   "P", // snipe_engine/ps62m.rs:3,44-48 on the PD7 machinery: k tries per slot that fill only once the dev's account is emptied
	"split":  "P", // snipe_engine/ps62m.rs:3,36-43 on the PD7 machinery: k tries per slot sa+2..sa+20 before the qualifying sale
	"bt1":    "P", // snipe_engine/ps57_bt.rs:2 "BT1 / BT2 ("busy token" dip pre-send"
	"bt2":    "P", // ps57_bt.rs:2
	"predl7": "P", // snipe_engine/ps52_predl7.rs:2-3 "a third pre-send arm kind "predl7" beside T2 and re-arm"
	"pd7v4":  "P", // snipe_engine/ps62k.rs:2,21 the PD7 value-list arms: "a real PD7-style window"
	"pd7v6":  "P", // ps62k.rs:2,21
	"wf1":    "P", // snipe_engine/ps62_wf1.rs:14 "The main loop arms a pre-send window"; the try only in its armed slot, the guard decides
	"pf2":    "P", // PF1 + PF2, one row (armCanon): snipe_engine/ps63_pf1.rs:2 "A PRE-SEND ARM AT THE CREATE"; :22, src/paper_arms.rs:157 "PF2 = a live PF1 window on a lean_only send profile"
	"pf1":    "P", // the engine's kind (its row is PF2's)
	"mc1":    "P", // snipe_engine/ps68_mc1.rs:11 "a window = a live pre-send window on THE PF1 MACHINERY"
	"lc":     "P", // /home/it/sniper-dip71 snipe_engine/ps71_lc.rs:2 "LEADCOPY (LC1), the LEADER BACK-RUN pre-send arm"; its sendctl.rs:67
	"reg":    "R", // snipe_engine/regpaper.rs:5-11 a pick decided on the dump, sent (or paper-landed) after it; sendctl.rs:66
	"mh3":    "R", // /home/it/sniper-dip66 src/mh3.rs:2,8 "buys right after ANOTHER WALLET's hard single-trade dump", TRIGGER = an EXECUTED sell
	"wide":   "P", // snipe_engine/psdl.rs:24,34 WIDE-DUMPER live: "the window opens through the T2 path itself" (log: no window, no paper)
	"qf2":    "P", // psdl.rs:29,34 QF2: the same
	// the arms that report their own state (statearms.go; /home/it/sniper-dip100-seller snipe_engine/)
	"both":  "P", // ps93_both.rs:2 "Pre-sent limit buys on a token in the slots where the .. SEER model .. says ON and the listed rivals' record strength is high"
	"sr1":   "P", // ps90_sr1.rs: SEER's would-windows (log only); BOTH's engine kind
	"sl1":   "P", // ps101_sl1live.rs: the tries of slot s leave before the holder's sale is seen; ps100_sl1.rs scores the slot ahead
	"rec1":  "P", // ps92_recon.rs:2 "THE REC ARM: pre-sent limit buys on ANY standard pump token while rivals with a good recent record are trying it"
	"mc3":   "P", // ps87_mc3.rs: MC1's arm with the retrained scorer, "a live pre-send window on THE PF1 MACHINERY"
	"sl2":   "P", // /home/it/sniper-dip115 ps112_sl2live.rs: SELLER's way, the tries of slot s leave ahead of the sale
	"sl3":   "P", // ps119_sl3live.rs: "behind the sale", the tries of a slot leave before the sale is known
	"sw1":   "P", // ps114_sw1live.rs: the same way for SWEEP's picks
	"mk2":   "P", // ps120_mk2.rs: MARKHOR 2 on the curve (notes; kind "mk2")
	poolKey: "P", // ps122_mk2plive.rs: "For a pick of slot s: 13 tries .. from .. slot s-1 on", ended when the sale is seen
	"bn1":   "P", // ps90_bn1.rs: "a live pre-send window on the re-arm path"
	// filters
	"crowdexit": "F", // src/crowdexit.rs:2 "fail our T2 / re-arm buy when a crowd of small holders is already leaving at landing"
}

// ArmType: an arm key's type, "P" | "R" | "F", or "?" for a kind this monitor does not know.
func ArmType(k string) string {
	if t, ok := armType[k]; ok {
		return t
	}
	return "?"
}

// ArmTypeWord: the type in words (the arm's card header).
func ArmTypeWord(t string) string {
	switch t {
	case "P":
		return "pre-send"
	case "R":
		return "reactive"
	case "F":
		return "filter"
	}
	return "type ?"
}

func armName(k string) string {
	switch k {
	case "rearm":
		return "RA"
	case "gd":
		return "GD-R" // the reactive GD (dip70a's paper names it so; GD-P is the pre-sent one)
	case "gdp":
		return "GD-P"
	case "lr1":
		return "LR1"
	case "mc1":
		return "MC1"
	case "pf1", "pf2": // one row (armCanon)
		return "PF2"
	case "crowdexit":
		return "CROWDEXIT"
	case "mh3":
		return "MH3"
	case "reg":
		return "REGULAR"
	case "lc":
		return "LC1" // dip71 LEADCOPY (its records: kind "lc", key "leadcopy")
	case "both":
		return "BOTH" // its records: kind "sr1", key "sr1"; its paper: kind "both"
	case "sl1":
		return "SELLER"
	case "sr1":
		return "SEER" // the model alone, from before BOTH (dip90 .. dip92)
	case "rec1":
		return "RECON"
	case "bn1":
		return "BOUNCER"
	case poolKey:
		return "MARKHOR POOLS"
	case "mk2":
		return "MARKHOR CURVE"
	case "sl2":
		return "SELLER2"
	case "sl3":
		return "SELLER 3"
	case "sw1":
		return "SWEEP"
	}
	return core.KindName(k)
}

// armKnown: the monitor has a name / type for this kind (a paper-only row then takes the monitor's name, not the engine's).
func armKnown(k string) bool {
	_, ok := armType[k]
	return ok
}

// ctlKey: an arm's key in the ledger control file when it is not the arm key itself.
func ctlKey(k string) string {
	switch k {
	case "reg":
		return "regular"
	case "lc":
		return "leadcopy"
	case "pf2": // PF1 / PF2's control key stays "pf1" (pf1ctl.rs; no "pf2" key)
		return "pf1"
	case "both": // BOTH's key is SEER's (dip93)
		return "sr1"
	}
	return k
}

func normMode(s string) string {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case "live", "on", "true":
		return "LIVE"
	case "log", "paper", "shadow":
		return "LOG"
	case "probe":
		return "PROBE"
	case "", "off", "false", "none":
		return "OFF"
	}
	return strings.ToUpper(s)
}

// ctlModes: the control section's key -> mode (the newest filter state).
func ctlModes(v *core.View) map[string]string {
	m := map[string]string{}
	c := sec(v, "control")
	if c == nil {
		return m
	}
	for _, mode := range jkeys(jget(c, "modes")) {
		for _, k := range jlist(c, "modes", mode) {
			if s, ok := k.(string); ok {
				m[s] = mode
			}
		}
	}
	for _, k := range jkeys(jget(c, "kinds")) {
		if s := jstr(c, "kinds", k, "mode"); s != "" {
			if strings.HasPrefix(s, "{") { // dip69: the key's value is its whole state ({"sch": "log", "sch_size": 0.1, ...})
				var o map[string]any
				x, ok := "", false
				if json.Unmarshal([]byte(s), &o) == nil {
					x, ok = o[k].(string)
				}
				if !ok {
					continue
				}
				s = x
			}
			if _, ok := m[k]; !ok {
				m[k] = s
			}
		}
	}
	return m
}

func (b *Board) arms(v *core.View, A *Acc) {
	rows := map[string]*ArmRow{}
	get := func(k string) *ArmRow {
		r := rows[k]
		if r == nil {
			r = &ArmRow{Key: k, Name: armName(k), Desc: armDesc[k], Type: ArmType(k), Mode: "OFF", order: len(armOrder) + len(rows)}
			for i, x := range armOrder {
				if x == k {
					r.order = i
				}
			}
			rows[k] = r
		}
		return r
	}
	modes := ctlModes(v)
	A.stModes(modes)
	// the live money by arm kind (v1's P&L BY ARM KIND: realized + rent back - failed tries)
	if kr, _ := v.KindRows(); v.PS.Active {
		for _, a := range kr {
			if a.Kind == "setup" && a.Fills == 0 && a.Sent == 0 {
				continue
			}
			if a.Kind != "t2" && a.Kind != "rearm" && a.Fills == 0 && a.Sent == 0 && a.Net == 0 {
				continue
			}
			r := get(A.canon(a.Kind)) // (PF1's kind "pf1" and a "pf2" add up on PF2's row, "sr1" is BOTH)
			r.Fills, r.Wins, r.Live, r.HasLive = r.Fills+a.Fills, r.Wins+a.Wins, r.Live+a.Net, true
			if a.Fills > 0 || a.Sent > 0 {
				r.Mode = "LIVE"
			}
		}
	}
	if r := rows["rearm"]; r != nil && v.RA.On {
		if m, ok := modes["rearm"]; ok {
			r.Mode = normMode(m)
		} else {
			r.Mode = "LIVE"
		}
	}
	if r := rows["t2"]; r != nil {
		r.Mode = "LIVE"
		if v.PSStopped != "" {
			r.Status = "stopped: " + v.PSStopped
		}
	}
	// the generic paper kinds (row 10, followers x0.8, net of the would-send tries)
	for _, key := range secKeys(v, "paper_") {
		k := strings.TrimPrefix(key, "paper_")
		if k == "mh1" || k == "wf1" || k == "bt" {
			continue
		}
		s := sec(v, key)
		r := get(k)
		r.Mode = modeMerge(r.Mode, jstr(s, "mode"))
		row := "10"
		if jget(s, "rows", row) == nil {
			if ks := jkeys(jget(s, "rows")); len(ks) > 0 {
				row = ks[0]
			}
		}
		if jget(s, "rows", row) != nil {
			r.Would, r.HasWould = int64(jf(s, "rows", row, "fills")), true
			r.Paper, r.HasPaper = jf(s, "rows", row, "x0.8")-jf(s, "try_cost"), true
			r.PaperWhy = "row " + row + ", followers x0.8, minus the would-send tries"
		} else {
			r.Would, r.HasWould = int64(jf(s, "arms")), true
		}
	}
	if s := sec(v, "paper_mh1"); s != nil {
		r := get("mh1")
		r.Mode = modeMerge(r.Mode, jstr(s, "mode"))
		r.Would, r.HasWould = int64(jf(s, "rows", "10", "fills")), true
		pnl := jf(s, "rows", "10", "pnl")
		bill := jf(s, "try_bill", "1", "0") // 6 tries a slot at 10,500 lamports
		if jget(s, "try_bill", "1", "0") == nil {
			bill = jf(s, "try_bill", "0", "0")
		}
		r.Paper, r.HasPaper = pnl*0.8-bill, jget(s, "rows", "10") != nil
		r.PaperWhy = "row 10 pnl x0.8 minus the tries' bill (6 a slot at 10,500)"
	}
	if s := sec(v, "mh1_live"); s != nil {
		r := get("mh1")
		if m := normMode(jstr(s, "mode")); m == "LIVE" {
			r.Mode = "LIVE"
		}
	}
	if s := sec(v, "paper_wf1"); s != nil {
		r := get("wf1")
		r.Mode = modeMerge(r.Mode, jstr(s, "mode"))
		for _, x := range jlist(s, "rows") {
			if jstr(x, "row") == "15" {
				r.Would, r.HasWould = int64(jf(x, "fills_035")), true
				r.Paper, r.HasPaper = jf(x, "net_035")/lamF, true
				r.PaperWhy = "row 15 at 0.35, net of the tries"
			}
		}
	}
	if s := sec(v, "wf1_live"); s != nil {
		if m := normMode(jstr(s, "mode")); m == "LIVE" {
			get("wf1").Mode = "LIVE"
		}
	}
	if s := sec(v, "paper_bt"); s != nil {
		for _, x := range jlist(s, "rows") {
			q := jstr(x, "seq")
			if q != "bt1" && q != "bt2" {
				continue
			}
			r := get(q)
			r.Mode = modeMerge(r.Mode, jstr(s, q))
			r.Would, r.HasWould = int64(jf(x, "fills_20_035")), true
			r.Paper, r.HasPaper = jf(x, "net_20_035"), true
			r.PaperWhy = "row 20 at 0.35, net of the tries"
		}
	}
	if s := sec(v, "pf1"); s != nil { // PF1's block (its status line, budgets, paper rows): PF2's row
		r := get("pf2")
		r.Mode = modeMerge(r.Mode, jstr(s, "mode"))
		r.Would, r.HasWould = int64(jf(s, "paper_row10_fills")), true
		if jget(s, "paper_row10_sum", "1") != nil {
			r.Paper, r.HasPaper = jf(s, "paper_row10_sum", "1"), true
			r.PaperWhy = "row 10, followers x0.8"
		}
		if l := jstr(s, "latch"); l != "" {
			r.Status = "stopped: " + strings.ReplaceAll(l, "_", " ")
		}
	}
	if s := sec(v, "d67"); s != nil {
		r := get("gd")
		r.Mode = modeMerge(r.Mode, jstr(s, "mode"))
		r.Would, r.HasWould = int64(jf(s, "would")), true
		if jget(s, "paper", "s30") != nil {
			r.Paper, r.HasPaper = jf(s, "paper", "s30", "sum"), true
			r.PaperWhy = "row s30 at the arm's size"
		}
		if pd := jf(s, "per_day"); pd > 0 {
			r.Status = fmt.Sprintf("%.0f events/day", pd)
		}
		if f := int64(jf(s, "fills")); f > 0 {
			r.Fills = f
		}
	}
	if A.LR1.Decisions > 0 || A.LR1.Papers > 0 {
		r := get("lr1")
		r.Mode = modeMerge(r.Mode, A.LR1.Mode)
		r.Would, r.HasWould = A.LR1.Would, true
		if A.LR1.Papers > 0 {
			r.Paper, r.HasPaper = A.LR1.Cal, true
			r.PaperWhy = "paper trades' S30 cal sum"
		}
	}
	for _, k := range []string{"mc1", "pf2", "mh3", "lc"} { // (CROWDEXIT: a filter, on the FILTERS tab)
		if n := A.Present[k]; n > 0 && rows[k] == nil {
			r := get(k)
			r.Mode = normMode(modes[ctlKey(k)])
			if k == "lc" && A.LCMode != "" { // dip71: its lc_status says its mode
				r.Mode = normMode(A.LCMode)
			}
			if r.Mode == "OFF" {
				r.Mode = "LOG"
			}
			r.Status = fmt.Sprintf("%d records", n)
		}
	}
	b.stRows(A, rows, get) // BOTH, SELLER (and RECON, MC3, BOUNCER when live): statearms.go
	// modes from the control state for the arms whose sections did not say; an arm with live fills that the control
	// state now has in log / off went back (a budget latch, a stop, or by hand)
	for k, r := range rows {
		m, ok := modes[ctlKey(k)]
		if !ok {
			continue
		}
		if r.Mode == "OFF" {
			r.Mode = normMode(m)
		} else if r.Mode == "LIVE" && k != "t2" && k != "rearm" && (normMode(m) == "LOG" || normMode(m) == "OFF") && r.Fills > 0 {
			r.Mode = normMode(m)
			if r.Status == "" {
				r.Status = fmt.Sprintf("back to %s after %d live fills", strings.ToLower(r.Mode), r.Fills)
			}
		}
	}
	if A.Sch != nil && A.Sch.N > 0 { // dip69 SCH: its own records say its mode, hold, budget (after the control state's guess)
		b.schRow(get("sch"), A)
	}
	for k, r := range rows { // these arms say themselves why they are held or went back to log
		if s := A.stStatusOf(ctlOf(k)); s != "" {
			r.Status = s
		}
	}
	var out []ArmRow
	for _, r := range rows {
		if r.Key == "setup" {
			continue
		}
		switch {
		case r.Mode == "LIVE" || r.Mode == "PROBE":
			r.Count = fmt.Sprintf("%d fills %dW", r.Fills, r.Wins)
			if r.Fills == 0 && r.HasWould && r.Key != "t2" && r.Key != "rearm" {
				r.Count = fmt.Sprintf("0 fills · %d would", r.Would)
			}
		case r.HasWould:
			r.Count = fmt.Sprintf("%d would", r.Would)
		default:
			r.Count = ""
		}
		out = append(out, *r)
	}
	sort.SliceStable(out, func(i, j int) bool {
		a, c := out[i], out[j]
		ra, rc := modeRank(a.Mode), modeRank(c.Mode)
		if (a.Key == "t2" || a.Key == "rearm") != (c.Key == "t2" || c.Key == "rearm") {
			return a.Key == "t2" || a.Key == "rearm"
		}
		if ra != rc {
			return ra < rc
		}
		return a.order < c.order
	})
	b.Arms = out
	// arms the control state names that are off and have no records: one line
	for _, k := range armOrder {
		if rows[k] != nil {
			continue
		}
		ck := k
		if k == "pf2" || k == "both" { // (its control key "pf1" / "sr1"; the other arms as before)
			ck = ctlKey(k)
		}
		if k == "both" && !A.hasBoth() { // SEER alone: no BOTH in this run
			continue
		}
		if m, ok := modes[ck]; ok && normMode(m) == "OFF" {
			b.ArmsOff = append(b.ArmsOff, armName(k))
		}
	}
	for _, k := range []string{"mc1", "pf2"} {
		if rows[k] == nil && !contains(b.ArmsOff, armName(k)) {
			b.ArmsOff = append(b.ArmsOff, armName(k))
		}
	}
}

func contains(l []string, s string) bool {
	for _, x := range l {
		if x == s {
			return true
		}
	}
	return false
}

func modeRank(m string) int {
	switch m {
	case "LIVE":
		return 0
	case "PROBE":
		return 1
	case "LOG":
		return 2
	}
	return 3
}

// modeMerge: LIVE wins (real fills say so); else the section's own mode.
func modeMerge(cur, s string) string {
	if cur == "LIVE" {
		return cur
	}
	if m := normMode(s); m != "OFF" || cur == "OFF" {
		return m
	}
	return cur
}

// ---------------------------------------------------------------------------------------------------------- trades

func shortLane(p string) string {
	p = strings.TrimSuffix(p, "-ps")
	switch p {
	case "speedlanding":
		return "speedland"
	case "flashblock":
		return "flashblock"
	}
	if len(p) > 10 {
		p = p[:10]
	}
	return p
}

func (b *Board) trades(v *core.View, A *Acc) {
	flags := map[string][]string{} // "w|mint" -> the LOG filters that flagged the fill (v2 names)
	if v.Filt != nil {
		for _, it := range v.Filt.Items {
			if it.Live {
				continue
			}
			k := fmt.Sprintf("%d|%s", it.W, it.Mint)
			for _, r := range it.Rules {
				if dismissed[r] {
					continue
				}
				n := filtName(r, "")
				if !contains(flags[k], n) {
					flags[k] = append(flags[k], n)
				}
			}
		}
	}
	var rows []TradeRow
	for _, tr := range v.Trades {
		if tr.Kind != "PS" && (tr.Land == nil || !tr.HasPnl) { // old runs' regular buys: the landed ones (their P&L is in NET)
			continue
		}
		armKey := "reg"
		if tr.Kind == "PS" {
			armKey = A.canon(core.TradeKind(tr))
		}
		r := TradeRow{ID: tr.ID, T: tr.T, Kind: tagOf(b.Tags, core.KindTag(tr)), Arm: armKey, Mint: tr.Mint, Pnl: tr.Pnl, HasPnl: tr.HasPnl, Path: tr.Path, Lane: shortLane(tr.Path),
			Exit: core.ExitShort(tr.PExit, tr.PExit)}
		r.Spend = tr.SolIn.Int()
		if r.Spend <= 0 {
			r.Spend = tr.Spend.Int()
		}
		if sp := tr.Spend.Int(); sp > 0 {
			r.Spend = sp
		}
		if r.HasPnl && r.Spend > 0 {
			r.Pct = float64(r.Pnl) / float64(r.Spend) * 100
		}
		w := int64(-1)
		if tr.W.Ok {
			w = tr.W.W
		}
		key := sk(tr.S, w, tr.Mint)
		f := A.Fills[key]
		arm := A.Arms[sk(tr.S, w)]
		real := A.Real[key]
		if f != nil && f.HasTxBehind {
			r.TxBehind, r.HasTx = f.TxBehind, true
		}
		if real != nil && real.HasWh {
			r.Whale, r.WhN, r.WhSum, r.HasWh = real.WhWallet, real.WhN, real.WhSum, true
		} else if arm != nil && arm.Whale != "" {
			r.Whale = arm.Whale
		}
		r.Flags = append(r.Flags, flags[fmt.Sprintf("%d|%s", w, tr.Mint)]...)
		if f != nil {
			for _, x := range f.Flags {
				if !contains(r.Flags, x) {
					r.Flags = append(r.Flags, x)
				}
			}
		}
		if p := A.P70.Pair(tr.S, w, tr.Mint); p != nil { // dip70: the window's paper next to its live outcome
			r.PaperE, r.PaperF, r.PaperC, r.HasPaperC, r.HasPaperE = p.ENet, p.F, p.Cond, p.HasC, true
		}
		b.why(&r, tr, f, arm, A, key)
		r.Detail = detail(&r, tr, f, arm, real)
		rows = append(rows, r)
		if r.HasPnl {
			b.Closed++
			if r.Pnl > 0 {
				b.Wins++
			}
		} else {
			b.Open++
		}
	}
	sort.SliceStable(rows, func(i, j int) bool { return rows[i].T > rows[j].T })
	b.Trades = rows
}

// why: the one-line reason of a trade, from what others did while we held (the tape; else the flow record).
func (b *Board) why(r *TradeRow, tr *core.Trade, f *FillInfo, arm *ArmInfo, A *Acc, key string) {
	var hold []TapeRow
	if f != nil {
		c := A.Close[key]
		ss, si := int64(0), int64(0)
		if c != nil {
			ss, si = c.SellSlot, c.SellIdx
		}
		hold = A.HoldTrades(f.Sess, f.Mint, f.Slot, f.Idx, ss, si)
	}
	if len(hold) > 0 {
		var run, best int
		var runSol, bestSol float64
		seen := map[string]bool{}
		for _, t := range hold {
			s := float64(t.Sol) / lamF
			if t.Buy {
				r.Bought += s
				run, runSol, seen = 0, 0, map[string]bool{}
				continue
			}
			r.Sold += s
			if !seen[t.User] {
				seen[t.User] = true
				run++
			}
			runSol += s
			if run > best || (run == best && runSol > bestSol) {
				best, bestSol = run, runSol
			}
		}
		r.Burst, r.BurstSol, r.HasFlow = best, bestSol, true
	} else if fl := A.Flow[key]; fl != nil {
		r.Bought, r.Sold, r.HasFlow = fl.Buy1, fl.Sell1, true
	}
	switch {
	case !r.HasPnl:
		r.Why = "open"
	case !r.HasFlow:
		if r.HasTx {
			r.Why = fmt.Sprintf("landed %d tx behind", r.TxBehind)
		}
	case r.Pnl < 0 && r.Burst >= 4 && r.BurstSol >= 1:
		r.Why, r.Alert = fmt.Sprintf("%d sellers in one burst (%s ◎)", r.Burst, f2(r.BurstSol)), true
	case r.Pnl >= 0 && r.Bought >= 0.05:
		r.Why = fmt.Sprintf("%s ◎ bought behind us", f2(r.Bought))
	case r.Pnl < 0 && r.Bought < 0.05 && r.Sold < 0.05:
		r.Why = "no buyers after us"
	case r.Pnl < 0 && r.Sold > r.Bought:
		r.Why = fmt.Sprintf("%s ◎ sold into our hold", f2(r.Sold))
	case r.Pnl < 0 && r.Bought < 0.05:
		r.Why = "no buyers after us"
	default:
		r.Why = fmt.Sprintf("+%s bought · −%s sold", f2(r.Bought), f2(r.Sold))
	}
	if r.HasPnl && r.Pct <= -14 && !r.Alert && len(r.Flags) > 0 {
		r.Alert = true
	}
}

func f2(x float64) string { return fmt.Sprintf("%.2f", x) }

func detail(r *TradeRow, tr *core.Trade, f *FillInfo, arm *ArmInfo, real *RealInfo) []DetailLine {
	var out []DetailLine
	add := func(l, t string) {
		if t != "" {
			out = append(out, DetailLine{l, t})
		}
	}
	// setup: the trigger
	if arm != nil && arm.Whale != "" {
		s := "whale " + core.Short(arm.Whale, 8)
		if arm.Pct > 0 {
			s += fmt.Sprintf(" %.0f%%", arm.Pct)
		}
		s += " dumped"
		if arm.Sol > 0 {
			s += fmt.Sprintf(" %s ◎", f2(arm.Sol))
		}
		if arm.HasDrop {
			s += fmt.Sprintf(" · dip %.0f%%", arm.Drop)
		}
		add("setup", s)
	}
	// our buy
	if f != nil {
		s := fmt.Sprintf("%s ◎", f2(float64(r.Spend)/lamF))
		switch {
		case f.HasSlotsTrig && f.SlotsTrig == 0:
			s += " · same slot"
		case f.SlotsSend == 0:
			s += " · in the send slot"
		case f.SlotsSend == 1:
			s += " · next slot"
		default:
			s += fmt.Sprintf(" · +%d slots", f.SlotsSend)
		}
		if f.HasTxBehind {
			if f.TxBehind <= 0 {
				s += " · 1st in block"
			} else {
				s += fmt.Sprintf(" · %d tx behind", f.TxBehind)
			}
		}
		if f.Path != "" {
			s += " · " + strings.TrimSuffix(f.Path, "-ps")
		}
		if f.Client != "" {
			s += " · " + f.Client
		}
		add("our buy", s)
	} else if tr.Path != "" {
		add("our buy", fmt.Sprintf("%s ◎ · %s", f2(float64(r.Spend)/lamF), strings.TrimSuffix(tr.Path, "-ps")))
	}
	if r.HasFlow {
		s := fmt.Sprintf("+%s ◎ bought · −%s ◎ sold", f2(r.Bought), f2(r.Sold))
		if r.Burst >= 3 {
			s += fmt.Sprintf("  (%d sellers in one burst)", r.Burst)
		}
		add("after", s)
	}
	if r.HasPnl {
		s := fmt.Sprintf("%s ◎ (%+.1f%%)", core.Sol(r.Pnl, true, 4, true), r.Pct)
		if r.Exit != "" {
			s += " · exit " + r.Exit
		}
		add("result", s)
	}
	if r.HasPaperE {
		s := fmt.Sprintf("model %s ◎ expected · fill %.0f%%", fmtS(r.PaperE, 4), r.PaperF*100)
		if r.HasPaperC {
			s += " · " + fmtS(r.PaperC, 4) + " ◎ if filled"
		}
		add("paper", s)
	}
	if len(r.Flags) > 0 {
		add("filters", strings.Join(r.Flags, ", ")+" flagged it")
	} else {
		add("filters", "none flagged it")
	}
	if f != nil && len(f.Holders) > 0 {
		var hs []string
		for i, h := range f.Holders {
			if i == 4 {
				break
			}
			hs = append(hs, fmt.Sprintf("%s %.1f%%", core.Short(h.W, 8), h.Pct))
		}
		add("holders", strings.Join(hs, " · "))
	}
	if real != nil && real.HasWh {
		if real.WhN <= 1 {
			add("whale", "first trade with us")
		} else {
			add("whale", fmt.Sprintf("%s · %d trades with us · net %+.3f ◎", core.Short(real.WhWallet, 8), real.WhN, real.WhSum))
		}
	}
	return out
}

// ---------------------------------------------------------------------------------------------------------- filters

// v2 names of the v1 filter keys (owner's table, 7 Dec)
var filtNames = map[string]string{
	"rfleet": "FLEETFLOW-OLD", "rfleet_live": "FLEETFLOW-OLD", "grp": "GROUPRISK", "guard": "LANDGUARD", "st": "SELLTIMER", "deeper": "DEEPLIMIT",
	"ctx85": "CTX85", "fleetra": "FLEETSHIELD", "small_floor": "HOLDFLOOR", "nohist": "FRESHWHALE", "crowdexit": "CROWDEXIT", "bdeep": "CROWDEXIT",
	"quiet": "QUIET", "create_slot": "CREATESLOT", "young_age": "AGE-1", "lone_whale": "LONEWHALE", "blocklist": "BLOCKLIST",
	"botdepth_live": "BOTDEPTH", "holder_loss": "HOLDERLOSS", "wh_loss": "WHALELOSS", "rearm_wh_loss": "DUMPERLOSS", "mint_ledger": "MINTLEDGER",
	"mintled": "MINTLEDGER", "fresh_holders": "FRESHHOLD", "fresh": "FRESH35", "rgate_live": "RIVALGATE", "fpnb_live": "NOBOT", "fpnb": "NOBOT",
	"breaker": "BREAKER", "cr_loss": "CREATORLOSS", "crlog": "CREATORLOSS", "cr_unfollowed": "CRUNFOLLOWED", "quiet3_a": "QUIET3A", "q3a": "QUIET3A",
	"eqgrp": "EQUALGROUP", "h2": "HYBRID2", "hc": "HOLDERCLOCK", "gcr": "BADCREATOR", "skip2": "SKIP2", "skip2_live": "SKIP2",
	"m2_unseen": "M2UNSEEN", "ga": "GA-FLOORS", "gd": "TOP5GUARD", "fanout": "FANOUT", "fanout_live": "FANOUT", "grpsign": "GRPSIGN",
	"grp_t2": "GRPSIGN", "wh_other": "WHALEMEAN", "fam": "FAMILY", "rearm_cap": "REARMCAP", "pause_window": "PAUSE",
}

var filtNotes = map[string]string{
	"create_slot": "whale bought in the first slot", "quiet": "no bot follow-up on the whale's dumps", "young_age": "token 1 slot old",
	"lone_whale": "lone whale, token > 10 s", "blocklist": "a listed wallet holds", "botdepth_live": "< 3 known bots traded it",
	"holder_loss": "a holder who cost us is in", "wh_loss": "this whale cost us before", "rearm_wh_loss": "this dumper cost us before",
	"mint_ledger": "we lost on this token", "mintled": "we lost on this token", "fresh_holders": "many brand-new holders", "rgate_live": "no rivals bidding",
	"rfleet": "re-arm waits for the fleet (dip47)", "rfleet_live": "re-arm waits for the fleet (dip47)", "grp": "fast sellers in at landing",
	"guard": "signing set still holding at landing", "st": "safe sell timer", "deeper": "deeper limit while a 6% holder stays", "ctx85": "context score",
	"fleetra": "re-arm fleet skip (rule A)", "small_floor": "small holders' floor at landing (rule B)", "nohist": "re-arm on a whale with no history (rule C)",
	"crowdexit": "the crowd left before we landed", "eqgrp": "equal-size holders", "h2": "HYBRID-2 arm rule", "hc": "holder clock",
	"ga": "2+ top holders left before we landed", "gd": "a top-5 holder left before we landed", "grpsign": "fast sellers in at signing",
	"fpnb": "no follower bot expected", "fpnb_live": "no follower bot expected", "skip2": "per-try loss model", "q3a": "dead token + new whale",
	"quiet3_a": "dead token + new whale", "crlog": "creator cost us before", "cr_loss": "creator cost us twice", "fanout": "whale spread over wallets",
	"breaker": "pause after 2 losses", "fresh": "fresh holders >= 35%", "gcr": "bad creator", "m2_unseen": "no scored dump before",
}

// dismissed: rules the FILTERS-3 study dismissed and the owner's v2 table does not name (not shown, never a trade's flag)
var dismissed = map[string]bool{"eqgrp": true, "h2": true, "hc": true}

func filtName(key, fallback string) string {
	if n, ok := filtNames[key]; ok {
		return n
	}
	if x := core.LogRuleOf(key); x != nil {
		return strings.ToUpper(strings.ReplaceAll(x.Name, " ", ""))
	}
	if fallback != "" {
		return fallback
	}
	return strings.ToUpper(key)
}

func verdictOf(saved float64, has bool, blocked int) string {
	switch {
	case blocked == 0:
		return "none"
	case !has:
		return "neutral"
	case saved > 0.005:
		return "earning"
	case saved < -0.005:
		return "costing"
	}
	return "neutral"
}

func (b *Board) filters(v *core.View, A *Acc, X Extras) {
	F := &b.Filters
	R := v.Filt
	add := func(r FiltRow) {
		r.Verdict = verdictOf(r.Saved, r.HasSave, r.Blocked)
		if r.Blocked == 0 {
			if !contains(F.Quiet, r.Name) {
				F.Quiet = append(F.Quiet, r.Name)
			}
			return
		}
		if r.Live {
			F.Live = append(F.Live, r)
		} else {
			F.Log = append(F.Log, r)
		}
	}
	if R != nil {
		for _, r := range R.Rows {
			if r.NA || dismissed[r.Key] {
				continue
			}
			fr := FiltRow{Key: r.Key, Name: filtName(r.Key, r.Name), Live: r.Type == "LIVE", Blocked: r.Blocked, Note: filtNotes[r.Key]}
			fr.WinN, fr.WinSol, fr.LoseN, fr.LoseSol = r.WinN, r.WinSol, r.LoseN, r.LoseSol
			if r.Cal {
				fr.Saved, fr.HasSave, fr.Src = r.CalNet(), r.CalWinN+r.CalLoseN > 0, "cal"
				fr.WinN, fr.WinSol, fr.LoseN, fr.LoseSol = r.CalWinN, r.CalWinSol, r.CalLoseN, r.CalLoseSol
			} else if r.WinN+r.LoseN > 0 {
				fr.Saved, fr.HasSave = r.Net(), true
				fr.Src = "real"
				if fr.Live {
					fr.Src = "paper"
				}
			}
			add(fr)
		}
		F.LiveBlocked, F.LogBlocked = R.LiveU.Blocked, R.LogU.Blocked
		lu := R.LiveU
		if R.Calib != nil {
			lu = R.LiveUCal
			F.LiveTot, F.LiveTotSrc = -(R.LiveUCal.WinSol + R.LiveUCal.LoseSol), "cal"
		} else {
			F.LiveTot, F.LiveTotSrc = -(R.LiveU.WinSol + R.LiveU.LoseSol), "paper"
		}
		F.LiveWinN, F.LiveWinSol, F.LiveLoseN, F.LiveLoseSol = lu.WinN, lu.WinSol, lu.LoseN, lu.LoseSol
		F.LogWinN, F.LogWinSol, F.LogLoseN, F.LogLoseSol = R.LogU.WinN, R.LogU.WinSol, R.LogU.LoseN, R.LogU.LoseSol
		F.LogTot = -(R.LogU.WinSol + R.LogU.LoseSol)
		F.RearmSkips = R.RearmSkips
	}
	// the dip65 rug guard rules
	if s := sec(v, "d65"); s != nil {
		if jget(s, "a") != nil {
			live := normMode(jstr(s, "a", "mode")) == "LIVE"
			fr := FiltRow{Key: "fleetra", Name: "FLEETSHIELD", Live: live, Note: filtNotes["fleetra"]}
			if live {
				fr.Blocked = int(jf(s, "a", "skipped", "a1") + jf(s, "a", "skipped", "a2") + jf(s, "a", "skipped", "both"))
			} else {
				fr.Blocked = int(jf(s, "a", "would", "a1") + jf(s, "a", "would", "a2") + jf(s, "a", "would", "both"))
				if n := jf(s, "a", "fills", "flagged"); n > 0 {
					fr.Saved, fr.HasSave, fr.Src = -jf(s, "a", "realized", "flagged")/lamF, true, "real"
					splitWL(&fr)
				}
			}
			add(fr)
		}
		if jget(s, "b") != nil {
			fr := FiltRow{Key: "small_floor", Name: "HOLDFLOOR", Live: normMode(jstr(s, "b", "mode")) == "LIVE", Note: filtNotes["small_floor"]}
			fr.Blocked = int(jf(s, "b", "fills", "would_abort"))
			if fr.Blocked > 0 {
				fr.Saved, fr.HasSave, fr.Src = -jf(s, "b", "realized", "would_abort")/lamF, true, "real"
				splitWL(&fr)
			}
			add(fr)
		}
		if jget(s, "c") != nil {
			fr := FiltRow{Key: "nohist", Name: "FRESHWHALE", Live: normMode(jstr(s, "c", "mode")) == "LIVE", Note: filtNotes["nohist"]}
			fr.Blocked = int(jf(s, "c", "would_skip"))
			if n := jf(s, "c", "fills"); n > 0 {
				fr.Saved, fr.HasSave, fr.Src = -jf(s, "c", "realized")/lamF, true, "real"
				splitWL(&fr)
			}
			add(fr)
		}
	}
	// dip68 CROWDEXIT: the fills it flagged (its own block comes with dip68's monitor)
	if A.Present["crowdexit"] > 0 || anyCrowd(A) {
		fr := FiltRow{Key: "crowdexit", Name: "CROWDEXIT", Live: normMode(ctlModes(v)["crowdexit"]) == "LIVE", Note: filtNotes["crowdexit"]}
		for _, t := range b.Trades {
			if contains(t.Flags, "CROWDEXIT") {
				fr.Blocked++
				if t.HasPnl {
					fr.Saved -= float64(t.Pnl) / lamF
					fr.HasSave, fr.Src = true, "real"
					if t.Pnl > 0 {
						fr.WinN++
						fr.WinSol += float64(t.Pnl) / lamF
					} else {
						fr.LoseN++
						fr.LoseSol += float64(t.Pnl) / lamF
					}
				}
			}
		}
		add(fr)
	}
	shown := map[string]bool{}
	for _, r := range append(append([]FiltRow(nil), F.Live...), F.Log...) {
		shown[r.Name] = true
	}
	var q []string
	for _, n := range F.Quiet {
		if !shown[n] {
			q = append(q, n)
		}
	}
	F.Quiet = q
	sort.SliceStable(F.Live, func(i, j int) bool { return F.Live[i].Saved > F.Live[j].Saved })
	sort.SliceStable(F.Log, func(i, j int) bool { return F.Log[i].Saved > F.Log[j].Saved })
	F.Blocklist = blocklistLine(v, X)
}

// splitWL: a row known only by its sum shows it on its win or lose side.
func splitWL(fr *FiltRow) {
	if fr.Saved < 0 {
		fr.WinN, fr.WinSol = fr.Blocked, -fr.Saved
	} else {
		fr.LoseN, fr.LoseSol = fr.Blocked, -fr.Saved
	}
}

func anyCrowd(A *Acc) bool {
	for _, f := range A.Fills {
		if f.CrowdExit != "" {
			return true
		}
	}
	return false
}

// blocklistLine: "N wallets (vX) · last: <its note>" from the blocklist file (the run_start's path or --blocklist).
func blocklistLine(v *core.View, X Extras) string {
	p := X.Blocklist
	if p == "" && v.Cur != nil {
		if bl, ok := v.Cur.RS.PSL["blocklist"].(map[string]any); ok {
			p, _ = bl["path"].(string)
		}
	}
	if p == "" {
		return ""
	}
	data, err := os.ReadFile(p)
	if err != nil {
		return "file " + p + " (not readable here)"
	}
	var o struct {
		Version any `json:"version"`
		Wallets []struct {
			W   string `json:"w"`
			Why string `json:"why"`
		} `json:"wallets"`
	}
	if json.Unmarshal(data, &o) != nil {
		return "file " + p + " (not JSON)"
	}
	s := fmt.Sprintf("%d wallets", len(o.Wallets))
	if o.Version != nil {
		s += fmt.Sprintf(" (v%v)", o.Version)
	}
	if fi, err := os.Stat(p); err == nil {
		s += " · changed " + core.T12Date(float64(fi.ModTime().UnixNano()), false)
	}
	if n := len(o.Wallets); n > 0 {
		last := o.Wallets[n-1]
		why := last.Why
		if len([]rune(why)) > 60 {
			why = string([]rune(why)[:60]) + "…"
		}
		s += " · last " + core.Short(last.W, 8)
		if why != "" {
			s += ": " + why
		}
	}
	return s
}

// ---------------------------------------------------------------------------------------------------------- lanes

func (b *Board) lanes(v *core.View, A *Acc) {
	s := sec(v, "lanes")
	byLane := map[string]*LaneRow{}
	var order []string
	get := func(l string) *LaneRow {
		r := byLane[l]
		if r == nil {
			r = &LaneRow{Lane: l, Landed: -1}
			byLane[l] = r
			order = append(order, l)
		}
		return r
	}
	for _, x := range jlist(s, "rows") {
		l := jstr(x, "lane")
		r := get(l)
		r.Tries = int64(jf(x, "run", "sent"))
		if land := jf(x, "run", "landings"); land > 0 {
			r.Landed = (land - jf(x, "run", "unseen")) / land
		}
		r.Alert = jget(x, "alert") == true
	}
	tx := map[string][]float64{}
	for _, f := range A.FillsInOrder() {
		if f.HasTxBehind && f.Path != "" {
			tx[f.Path] = append(tx[f.Path], float64(f.TxBehind))
		}
	}
	for _, t := range b.Trades {
		if t.Path == "" {
			continue
		}
		r := get(t.Path)
		r.Fills++
		if t.HasPnl {
			r.Pnl += t.Pnl
		}
	}
	for p, xs := range tx {
		r := get(p)
		sort.Float64s(xs)
		r.TxBehind, r.HasTx = median(xs), true
	}
	for _, l := range order {
		r := byLane[l]
		if r.Tries == 0 && r.Fills == 0 {
			continue
		}
		b.Lanes = append(b.Lanes, *r)
	}
	sort.SliceStable(b.Lanes, func(i, j int) bool { return b.Lanes[i].Tries > b.Lanes[j].Tries })
}

func median(xs []float64) float64 {
	n := len(xs)
	if n == 0 {
		return 0
	}
	if n%2 == 1 {
		return xs[n/2]
	}
	return (xs[n/2-1] + xs[n/2]) / 2
}

// ---------------------------------------------------------------------------------------------------------- other

func (b *Board) side(v *core.View, A *Acc, X Extras) {
	if X.FRA != nil {
		b.Side = append(b.Side, fraLine(X.FRA, X.FRAName))
	}
	if X.Flash != "" {
		b.Side = append(b.Side, flashLine(X.Flash))
	}
	if X.Payout != "" {
		b.Side = append(b.Side, payoutLine(X.Payout, X.NowS))
	}
	if l := b.sellerLine(A); l != nil { // dip100 SELLER (statearms.go)
		b.Side = append(b.Side, *l)
	}
	if b.P70 != nil {
		b.Side = append(b.Side, p70Line(b.P70))
	}
	if len(A.Preloads) > 0 {
		var ok, stale []string
		for _, k := range sortedKeys(A.Preloads) {
			p := A.Preloads[k]
			switch {
			case !p.OK:
				stale = append(stale, k+" failed")
			case p.AgeMin > 20:
				stale = append(stale, fmt.Sprintf("%s %.0f min old", k, p.AgeMin))
			default:
				ok = append(ok, k)
			}
		}
		l := SideLine{Name: "PRELOADS"}
		if len(stale) == 0 {
			l.Text = "fresh at start: " + strings.Join(ok, ", ")
		} else {
			l.Text = "stale at start: " + strings.Join(stale, ", ")
			if len(ok) > 0 {
				l.Text += " · fresh: " + strings.Join(ok, ", ")
			}
			l.Sev = "warn"
		}
		b.Side = append(b.Side, l)
	}
}

// fraLine: the FRA journal's MH3 (its newest mh3_status): mode, would-fires and their rate against the study's band.
func fraLine(F *Acc, name string) SideLine {
	l := SideLine{Name: "FRA"}
	if F.MH3 == nil {
		l.Text = "no MH3 status yet in " + name
		return l
	}
	m := F.MH3
	mode := normMode(fmt.Sprint(m["mode"]))
	would := jf(m, "would")
	if would == 0 {
		would = jf(m, "would_fire")
	}
	l.Text = "MH3 " + strings.ToLower(mode) + fmt.Sprintf(" · %.0f would", would)
	t := jf(m, "t")
	if F.MH3T0 > 0 && t > float64(F.MH3T0) {
		h := (t - float64(F.MH3T0)) / 3600e9
		if h > 0.25 {
			rate := would / h
			switch {
			case rate < 24:
				l.Text += fmt.Sprintf(" · rate low (%.0f/h)", rate)
				l.Sev = "warn"
			case rate > 44:
				l.Text += fmt.Sprintf(" · rate high (%.0f/h)", rate)
				l.Sev = "warn"
			default:
				l.Text += fmt.Sprintf(" · rate ok (%.0f/h)", rate)
			}
		}
	}
	if f := jf(m, "fills"); f > 0 {
		l.Text += fmt.Sprintf(" · %.0f fills", f)
	}
	if n, ok := jnum(jget(m, "wallet_run_net")); ok && n != 0 {
		l.Text += fmt.Sprintf(" · net %+.3f ◎", n/lamF)
	}
	return l
}

// flashLine: a FLASH probe file: a JSON report's verdict / fills, or a journal's line count.
func flashLine(p string) SideLine {
	l := SideLine{Name: "FLASH"}
	data, err := os.ReadFile(p)
	if err != nil {
		l.Text, l.Sev = "cannot read "+p, "warn"
		return l
	}
	var o map[string]any
	if json.Unmarshal(data, &o) == nil {
		var parts []string
		for _, k := range []string{"verdict", "status", "fills", "landed", "same_slot", "net"} {
			if x, ok := o[k]; ok {
				parts = append(parts, fmt.Sprintf("%s %v", k, x))
			}
		}
		l.Text = strings.Join(parts, " · ")
		if l.Text == "" {
			l.Text = "report " + p
		}
		return l
	}
	n := strings.Count(string(data), "\n")
	l.Text = fmt.Sprintf("%d records in %s", n, p)
	return l
}

// payoutLine: the payout-snipe bot's log: running (a heartbeat in the last 10 min) or stopped, its P&L and the quote gate.
func payoutLine(p string, nowS float64) SideLine {
	l := SideLine{Name: "PAYOUT"}
	f, err := os.Open(p)
	if err != nil {
		l.Text, l.Sev = "cannot read "+p, "warn"
		return l
	}
	defer f.Close()
	st, _ := f.Stat()
	size := st.Size()
	from := max(0, size-256<<10)
	buf := make([]byte, size-from)
	f.ReadAt(buf, from)
	lines := strings.Split(strings.TrimRight(string(buf), "\n"), "\n")
	state, pnl, gate, taken := "", "", "", ""
	for _, ln := range lines {
		switch {
		case strings.Contains(ln, "stopped.") || strings.Contains(ln, "shutdown requested"):
			state = "stopped"
		case strings.Contains(ln, "heartbeat"):
			state = "running"
			if i := strings.Index(ln, "pnl_total="); i >= 0 {
				pnl = strings.Fields(ln[i+10:])[0]
			}
			if i := strings.Index(ln, "taken="); i >= 0 {
				taken = strings.Fields(ln[i+6:])[0]
			}
		}
		if i := strings.Index(ln, "QUOTE GATE: "); i >= 0 {
			if fs := strings.Fields(ln[i+12:]); len(fs) >= 3 {
				gate = fs[0] + " / " + fs[2]
			}
		}
	}
	if nowS == 0 {
		nowS = float64(time.Now().Unix())
	}
	if state == "running" && nowS-float64(st.ModTime().Unix()) > 600 {
		state = "silent " + core.Dur(nowS-float64(st.ModTime().Unix()), true)
		l.Sev = "warn"
	}
	if state == "" {
		state = "?"
	}
	l.Text = "bot " + state
	if gate != "" {
		l.Text += " · gate " + gate
	}
	if taken != "" {
		l.Text += " · taken " + taken
	}
	if pnl != "" {
		l.Text += " · pnl " + pnl + " ◎"
	}
	return l
}

// ---------------------------------------------------------------------------------------------------------- needs you

func (b *Board) needs(v *core.View, A *Acc) {
	seen := map[string]bool{}
	add := func(sev, s string) {
		if !seen[s] {
			seen[s] = true
			b.Needs = append(b.Needs, Need{sev, s})
		}
	}
	live := b.Running || v.Status == "STOPPING"
	v1 := func(sub string) bool {
		for _, a := range v.Alerts {
			if strings.Contains(strings.ToLower(a.Text), sub) {
				return true
			}
		}
		return false
	}
	if b.HasKill && b.KillDist < 0.15*lamF && live && !v1("kill switch") {
		add("bad", fmt.Sprintf("kill switch %s ◎ away", core.Sol(b.KillDist, true, 3, false)))
	}
	if b.LockFire && !v1("profit lock") {
		add("bad", "profit lock fired: no new buys")
	} else if b.HasLock && b.LockDist < 0.15*lamF && live && b.LockDist != b.KillDist && !v1("profit lock") {
		add("warn", fmt.Sprintf("profit lock %s ◎ away", core.Sol(b.LockDist, true, 3, false)))
	}
	if v.HasBudget && v.BudgetLeft <= 0 {
		add("bad", "budget used up")
	}
	// dipmon v1's own alerts (kill switch, panics, refused starts, a stalled log, fees / fills against the budget, stops,
	// send paths refusing / unhealthy, poll errors, runtime lag, the end check), the local-copy note left out
	for _, a := range v.Alerts {
		if (a.Level == "bad" || a.Level == "warn") && !strings.Contains(a.Text, "incomplete copy") {
			add(a.Level, a.Text)
		}
	}
	for _, l := range b.Lanes {
		if l.Alert {
			add("warn", "lane "+l.Lane+" unhealthy")
		}
	}
	if M := v.Model; M != nil && len(M.Refused) > 0 && live {
		add("warn", fmt.Sprintf("engine refused %d control value(s): %s", len(M.Refused), cut(M.Refused[len(M.Refused)-1], 70)))
	}
	for _, r := range b.Arms {
		if (strings.HasPrefix(r.Status, "stopped") || strings.HasPrefix(r.Status, "back to") || strings.HasPrefix(r.Status, "HELD") ||
			strings.HasPrefix(r.Status, "asked live") || (r.Key == "sch" && strings.HasPrefix(r.Status, "ledger NOT"))) && r.Key != "t2" {
			add("warn", r.Name+" "+r.Status)
		}
	}
	if x := A.sellerView(); x != nil { // dip100: SELLER refused a start file, or its thread is gone (OTHER has the whole block)
		for _, s := range x.Stop {
			add("warn", "SELLER "+cut(s, 90))
		}
	}
	if x := b.P70; x != nil { // dip70: a live arm outside the owner's bar, a model file the engine refused
		for _, n := range x.Drift {
			add("warn", "paper drift on "+n+": propose a model refresh")
		}
		if x.Refused != "" {
			s := "paper model refused"
			if x.InUse != "" {
				s += ", " + x.InUse + " stays in use"
			}
			if x.RefusedPath != "" {
				s += ": " + filepathBase(x.RefusedPath)
			}
			add("warn", s+": "+cut(x.Refused, 70))
		}
	}
	b.armLimits(A, add)
	for _, t := range b.Trades {
		if t.Alert && t.HasPnl && t.Pct <= -14 && b.NowNS-float64(t.T) < 6*3600e9 {
			add("warn", fmt.Sprintf("%s %s %+.0f%%: %s (attack check)", t.Kind, core.Short(t.Mint, 8), t.Pct, t.Why))
			break
		}
	}
	if b.Market == "weak" {
		add("warn", "market weak: "+b.MktNote)
	}
	for _, s := range b.Side {
		if s.Sev == "bad" {
			add("bad", s.Name+" "+s.Text)
		}
	}
	sort.SliceStable(b.Needs, func(i, j int) bool { return b.Needs[i].Sev == "bad" && b.Needs[j].Sev != "bad" })
}

func cut(s string, n int) string {
	r := []rune(s)
	if len(r) <= n {
		return s
	}
	return string(r[:n-1]) + "…"
}

func filepathBase(p string) string {
	if i := strings.LastIndexByte(p, '/'); i >= 0 {
		return p[i+1:]
	}
	return p
}
