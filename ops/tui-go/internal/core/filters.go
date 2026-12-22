package core

// FILTERS (the owner, 10-30: "a page where i can see how many winners and losers we skipped live, with their reason and
// an overview how much each filter +- saved us or cost us"): what each pre-send filter blocked and what those blocks
// would have made. A port of ops/strategies/presend/prevent/forward/filters_report.py (the table, to the 1e-9 SOL) and
// of loss_brief.py's per-position rules (group risk, holder clock, bad creator).
//
//   LIVE filters (they changed what the engine did), scored on the shadow's paper (row c: every T2 trigger, the
//   standard 0.88x limit, its own fills; P&L scaled to the live size = PAPER ESTIMATE):
//     quiet / create_slot / young_age / lone_whale   a skipped T2 trigger (presend_live_skip, not a re-arm, with
//                                                     "trig") -> the shadow window on the same trigger sig
//                                                     (presend_arm.w) -> presend_exit row c net_cheap (else pnl) x
//                                                     live size / shadow size; blocked = every skip, W/L = the ones
//                                                     whose shadow window filled
//     deeper limit                                    a T2 window with an attempt at drop > 0.125 that never filled
//                                                     live, scored via the shadow window of its trigger; its "deep"
//                                                     fills (bought >= 15% down) are counted apart, and their real
//                                                     P&L vs the shadow paper is the deeper limit's gain
//   LOG-ONLY rules (log, would-have) on the run's real fills (presend_live_realized, keyed (w, mint)):
//     bad creator (gcr; with the ledger seed), safe sell timer (ann.st_block), group risk (ann.grp_block, else the
//     risky holders summed >= 6%), holder clock approx (a holder >= 6% with >= 5 holds and h3 >= 0.3), ctx85 (only
//     when no deeper limit ran)
//
// The records are kept as they come (whole file, every session, like the script); the table is computed on demand
// and cached per records version.

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

// GcrSeedDefaults: where the bad-creator ledger seed is looked for when --gcr-seed is not given (the node's, the
// local copy's).
var GcrSeedDefaults = []string{"/root/dip/gcr_seed.json", "/home/moiz/sniper-data/prevent/forward/gcr_seed.json"}

const noW = int64(-1 << 62) // a record without "w" (Python None)

// FKey is a live position's key (w, mint).
type FKey struct {
	W    int64
	Mint string
}

type fHolder struct {
	W    string   `json:"w"`
	Pct  *float64 `json:"pct"`
	N    *float64 `json:"n"`
	H3   *float64 `json:"h3"`
	Risk *float64 `json:"risk"`
	Hz3  *float64 `json:"hz3"`
}

type fAnn struct {
	Creator  *string         `json:"creator"`
	CrPct    *float64        `json:"cr_pct"`
	StBlock  any             `json:"st_block"`
	Ctx85    any             `json:"ctx85"`
	GrpBlock json.RawMessage `json:"grp_block"`
	GrpPct   *float64        `json:"grp_pct"`
	Holders  []fHolder       `json:"holders"`
	Guard    json.RawMessage `json:"guard"` // dip30: the landing guard {block, pct, set: [{w, sign_pct, land_pct}]}
}

// fGuard: dip30's landing guard on a fill: the wallets chosen at signing, their holdings at our landing summed (pct)
// and its would-block.
type fGuard struct {
	Block any      `json:"block"`
	Pct   *float64 `json:"pct"`
	Set   []struct {
		W       string   `json:"w"`
		SignPct *float64 `json:"sign_pct"`
		LandPct *float64 `json:"land_pct"`
	} `json:"set"`
}

// guard: the landing guard when the fill logged it (nil = the field is absent: a run before dip30).
func (a *fAnn) guard() *fGuard {
	if len(a.Guard) == 0 || string(a.Guard) == "null" {
		return nil
	}
	var g fGuard
	if json.Unmarshal(a.Guard, &g) != nil {
		return nil
	}
	return &g
}

// LandingGuard: the landing guard's would-block (ann.guard.block).
func (a *fAnn) LandingGuard() bool {
	g := a.guard()
	return g != nil && fTruthy(g.Block)
}

type fTrig struct {
	Sig  string          `json:"sig"`
	Mint string          `json:"mint"`
	T    json.RawMessage `json:"t"`
	Slot *int64          `json:"slot"` // dip73: a re-arm dump's slot (its RA skip shadow's window starts at + 3)
}

type fRec struct {
	Ev       string          `json:"ev"`
	W        *int64          `json:"w"`
	Mint     string          `json:"mint"`
	Sig      string          `json:"sig"`
	Row      *string         `json:"row"`
	Kind     *string         `json:"kind"`
	Why      *string         `json:"why"`
	T        json.RawMessage `json:"t"`
	NetCheap json.RawMessage `json:"net_cheap"`
	Pnl      json.RawMessage `json:"pnl"`
	Spend    *float64        `json:"spend"`
	Entry    *struct {
		SolIn *float64 `json:"sol_in"`
	} `json:"entry"`
	Trig *fTrig          `json:"trig"`
	Dump *fTrig          `json:"dump"` // a re-arm's dump (dip36: its blocklist skips)
	Ann  json.RawMessage `json:"ann"`
	Deep any             `json:"deep"`
	F3   *fF3            `json:"f3"` // dip32 (--presend-live-f3-log) on an arm
	// dip34/35 log-only arm fields: the equal-size group (--presend-live-eqgrp-log), the creator gate's record (cr.would with
	// --presend-live-cr-log on); dip35 presend_live_fam: the bundle family read
	Eqgrp *struct {
		Flag bool     `json:"flag"`
		N    *float64 `json:"n"`
		Pct  *float64 `json:"pct"`
		Sum  *float64 `json:"sum"`
	} `json:"eqgrp"`
	Cr *struct {
		Would *string  `json:"would"`
		N     *float64 `json:"n"`
		Sum   *float64 `json:"sum"`
	} `json:"cr"`
	Fam *float64 `json:"fam"`
	// dip37 the whale / holder ledgers' verdicts on an arm record (both rules; the log-mode would-skips)
	WhSumHit  *bool `json:"wh_sum_hit"`
	WhMeanHit *bool `json:"wh_mean_hit"`
	WhWould   *bool `json:"wh_would"`
	HlWould   *bool `json:"hl_would"`
	// dip78 "blocklist_rearm": "log": a re-arm arm whose check a blocklist hit would have skipped ({wallet, role, pct, why})
	BlWould json.RawMessage `json:"bl_would"`
	// dip37 HYBRID-2 (--presend-live-m2seen-log): the arm's verdict and its inputs
	H2Keep *bool    `json:"h2_keep"`
	Nd     *float64 `json:"nd"`
	M2max  *float64 `json:"m2max"`
	Hit    *bool    `json:"hit"`
	// dip36 presend_live_fpnb (FP-NOBOT, log-only): the stage ("arm" / "send" / "fill"), its would-block, score and threshold
	Stage *string  `json:"stage"`
	Block *bool    `json:"block"`
	Score *float64 `json:"score"`
	Thr   *float64 `json:"thr"`
	// dip36 live gate: presend_live_fpnb_window (withheld sends of a window, filled or not)
	Withheld *float64 `json:"withheld"`
	// dip37b: a window's SKIP-2 gate withheld sends (presend_live_fpnb_window)
	S2Withheld *float64 `json:"s2_withheld"`
	Filled     *bool    `json:"filled"`
	Skip2      *struct {
		Score *float64 `json:"score"`
		Thr   *float64 `json:"thr"`
		Skip  *bool    `json:"skip"`
	} `json:"skip2"` // dip36 skip2 (log-only) on the FP-NOBOT records
	RecvN  *float64 `json:"recv_n"`
	CsPct  *float64 `json:"cs_pct"`
	FamErr *string  `json:"err"`
	// dip39 bot depth on a fill (the gate's verdict at the filling attempt; mode "log" = would have withheld when block)
	Botdepth *struct {
		Mode  *string  `json:"mode"`
		Block *bool    `json:"block"`
		N     *float64 `json:"n"`
		Min   *float64 `json:"min"`
		Slots *float64 `json:"slots"`
	} `json:"botdepth"`
	// dip79 CROWDEXIT2 on a fill: the wide holder set's verdict at our buy's position (next to crowdexit)
	Crowdexit2 *struct {
		WouldAbort *bool    `json:"would_abort"`
		N          *float64 `json:"n"`
		Below      *float64 `json:"below"`
		K          *float64 `json:"k"`
		NA         *float64 `json:"n_a"`
		KA         *float64 `json:"k_a"`
		BelowA     *float64 `json:"below_a"`
		By         *string  `json:"by"`
	} `json:"crowdexit2"`
}

// fGateWin: a window the dip36 no-bot gate withheld sends of (presend_live_fpnb_window)
type fGateWin struct {
	k        FKey
	kind     string
	withheld int
	filled   bool
	t        int64
}

// fShArm: a shadow window (presend_arm), with its row c exit (net_cheap) and armed slots bound in record order (an engine
// restart reuses the window ids: each exit / disarm belongs to the latest arm with its w)
type fShArm struct {
	sig      string
	w        int64
	exit     *float64
	slots    int64
	hasSlots bool
}

// fWithWin: a live window a per-send gate withheld sends of (bot depth, blocklist per-send): its first withheld record
type fWithWin struct {
	kind string // "T2" | "RA"
	n    int
	t    int64
}

// fLog35: the dip34/35 log-only verdicts of one live position (keyed like the arm)
type fLog35 struct {
	eq, cr, fam bool
	eqWhy       string
	crWhy       string
	famWhy      string
	fpnb        bool // dip36: FP-NOBOT would have blocked the send that filled (stage "fill")
	fpnbSet     bool
	fpnbWhy     string
	skip2       bool // dip36: SKIP-2 per-send would have skipped the send that filled
	skip2Set    bool
	skip2Why    string
	h2          bool // dip37: HYBRID-2's arm rule would not have kept the arm (h2_keep false)
	h2Why       string
	whOther     bool // dip37: the whale ledger's OTHER rule (mean when sum is live, sum when mean is) would have skipped the arm
	whWould     bool // dip37: the whale / holder ledger in "log" mode would have skipped the arm
	hlWould     bool
	bd          bool // dip39: bot depth in log mode would have withheld the filling attempt
	bdWhy       string
	blRa        bool // dip78: "blocklist_rearm" log: the re-arm check's blocklist hit would have skipped the arm
	blRaWhy     string
	cx2         bool // dip79: CROWDEXIT2 (the wide holder set) would have aborted the fill
	cx2Why      string
}

// fF3: dip32's log-only arm fields: QUIET3-A (T2 quiet token + whale with <= 3 dumps) and the fresh holders (TAIL G3 at >= 35%).
type fF3 struct {
	Q3a     bool     `json:"q3a"`
	N120    *float64 `json:"n_120s"`
	WhDumps *float64 `json:"wh_dumps"`
	Fresh   *float64 `json:"fresh"`
	FreshN  *float64 `json:"fresh_n"`
}

func (r *fRec) w() int64 {
	if r.W == nil {
		return noW
	}
	return *r.W
}

// fLedgerEv: the bad-creator ledger's inputs in record order (an armed window's annotation, a realized position), so
// the flags can be replayed from any seed.
type fLedgerEv struct {
	arm     bool
	k       FKey
	hasAnn  bool // the arm had a non-null "ann"
	truthy  bool // that "ann" is a non-empty object (Python: `if a`)
	creator string
	crPct   float64
	pnl     float64
}

type fSkip struct {
	why, sig, mint string
	t              int64
	ra             bool  // dip36: a re-arm skip (rearm_blocklist; no shadow window: unscored)
	dslot          int64 // dip73: a re-arm skip's dump slot (its RA skip shadow window starts at + 3); -1 unknown
}

// dip73: an RA skip shadow's paper (engine ps73_rss.rs / paper_online.rs: paper_window src "rearm_skip_shadow", arm "rearm_skip")
type fRaSh struct {
	net, f, sample float64
	skip           string
}

// FMove: the price move over a shadow window (the engine's presend_disarm "move", 11-03+): the highest / lowest price
// (% vs the trigger's post price) over the token's trades inside the window, and how many trades.
type FMove struct {
	Max float64 `json:"max_pct"`
	Min float64 `json:"min_pct"`
	N   int     `json:"n"`
}

type fFill struct {
	k    FKey
	ann  *fAnn
	deep bool
	t    int64
}

type fArm struct {
	mint string
	t    int64
}

// FiltAcc gathers the records the filters table needs.
type FiltAcc struct {
	ver      int64
	shW      map[string]int64   // shadow: trigger sig -> w
	shExit   map[int64]*float64 // shadow w -> row c P&L (SOL; nil = no value)
	shSize   map[int64]float64  // shadow w -> row c size (SOL; the first fill)
	skips    []fSkip
	raSkips  int64
	// dip73: the RA skip shadows' paper by (mint, window's first slot = dump slot + 3)
	raSh map[FKey]fRaSh
	// dip73: FLEETSHIELD's (dip65 rule A) re-arm skips, scored by their RA skip shadows when the run wrote them
	raFleet []fSkip
	// dip89: BUNDLEBAIT's re-arm skips (rearm_bundlebait / rearm_bundlebait_b), scored by their RA skip shadows when the run wrote them
	raBB []fSkip
	liveSig  map[int64]string // live T2 w -> its trigger sig
	liveArm  map[int64]fArm   // live T2 w -> mint, time (the latest arm)
	kind     map[FKey]string
	ledger   []fLedgerEv
	deepW    map[int64]bool
	deepOrd  []int64
	fills    map[int64]bool
	fillAnn  map[FKey]*fFill
	fillOrd  []FKey
	real     map[FKey]float64
	realOrd  []FKey
	liveSize float64
	hasSize  bool
	anyAnn   bool
	anyGuard bool             // a fill logged the landing guard (dip30+)
	armF3    map[FKey]*fF3    // dip32: an arm's log-only "f3"
	log35    map[FKey]*fLog35 // dip34/35: eqgrp flag / cr.would / fam hit
	anyEq    bool             // an arm carried "eqgrp" (dip34 --presend-live-eqgrp-log)
	anyCrLog bool             // an arm carried "cr" (the creator gate's record)
	anyFam   bool             // a presend_live_fam record (dip35)
	anyFpnb  bool             // a presend_live_fpnb fill record (dip36)
	anySkip2 bool             // a fill record with "skip2" (dip36)
	anyH2    bool             // an arm record with "h2_keep" (dip37 HYBRID-2 log)
	// dip37: the run is a dip37 run with a ledger / A/B / HYBRID-2 flag (its rows show from the start, at 0 too); the ledgers on, the
	// whale rule's live mode (mean), the control file's modes (live = true), the stale-hold withheld sends
	d37, whOn, hlOn, whMean bool
	modeWh, modeHl          bool
	fpStale                 int
	// dip37b the SKIP-2 live gate: live (a flag / the control file / a withheld record), its withheld / stale sends, its windows
	s2Live          bool
	s2Held, s2Stale int
	s2Win           []fGateWin
	fpWin           []fGateWin       // dip36 live gate: windows with withheld sends
	fpHeld          int              // dip36 live gate: presend_live_fpnb_withheld records (sends withheld)
	moves           map[int64]*FMove // shadow w -> the window's price move (presend_disarm "move"; absent before 11-03)
	// dip39 bot depth (LIVE gate): its withheld sends grouped by window (w, mint: first record's time, kind); the fills that ran it
	// in log mode (botdepth.block on a fill = would have withheld it)
	bdWin   map[FKey]*fWithWin
	bdOrd   []FKey
	bdHeld  int
	anyBdLg bool
	// dip78: a re-arm arm carried bl_would ("blocklist_rearm": "log")
	anyBlRa bool
	// dip79: a fill carried a crowdexit2 verdict
	anyCx2 bool
	// dip36 blocklist per-send check (presend_live_blocklist_withheld): withheld sends by window
	blWin  map[FKey]*fWithWin
	blOrd  []FKey
	blHeld int
	// v4: the paper partition (snapshot "paper" line): shadow w -> row c armed slots, live T2 trigger sig -> w, attempts per w
	shArms   []fShArm      // the shadow's windows in arm order
	shCur    map[int64]int // shadow w -> its latest arm (index in shArms)
	skipSig  map[string]bool
	liveCur  map[int64]int  // live w -> its latest arm (index in liveSent)
	liveSent []int          // per live arm: real (not dry) tries sent
	liveSigA map[string]int // live T2 trigger sig -> its arm (index in liveSent)
	shSize0  float64        // the first row c fill's size (SOL)
	hasSh0   bool
	q3Live   bool                    // QUIET3-A runs live (run_start presend_live.quiet3a, or a "quiet3_a" skip)
	anyWide  bool                    // v4: a wide shadow record (dip30+)
	rs       *RuleState              // v4: the LOG rule registry's own records (logrules.go)
	fillObj  map[FKey]map[string]any // v4: each position's first fill record, decoded (the registry's verdicts)
	plKeys   map[string]bool         // v4: the latest run_start's presend_live keys (the build inference of runs before "ENGINE BUILD:")
	// v5 (dip47): the pause's skipped arms (no record per trigger: ledger_mode "off" records, run_end), the re-arm fleet rule's live
	// withheld windows (presend_live_rearm_fleet), a dip47 filter-state record seen
	pauseSkips, pauseEnd int64
	pauseAny, d47        bool
	rfWin                []fGateWin
	// v5 fix (11-11, r84): each switchable filter's mode over the run (start flags, dip43 / dip47 control keys, the filter state),
	// so a row's label says what the filter really did (a LIVE mint ledger is a LIVE row, not "mint ledger (log)")
	modes map[string][]string // state key -> modes in order (consecutive duplicates folded)
	rgWin []fGateWin          // v5 (dip49): T2 windows with rival-gate withheld tries

	cache     *FiltReport
	cacheVer  int64
	cacheSeed string
	cacheCal  *Calib
}

// inferPlus: the build of a run whose log has no "ENGINE BUILD:" line, from the newest feature its records show ("" = none of
// these: the dip26 / dip24 / ... inference).
func (F *FiltAcc) inferPlus() string {
	k := F.plKeys
	switch {
	case k["skip2_live"]:
		return "dip37c+"
	case k["wh_loss"] || k["holder_loss"] || k["ledger_control"] || k["m2seen"]:
		return "dip37+"
	case k["fpnb_log"] || k["fpnb_live"] || k["blocklist"] || k["skip2_log"]:
		return "dip36+"
	case k["fam_log"]:
		return "dip35+"
	case k["cr_loss"] || k["creator_state"]:
		return "dip32+"
	case F.anyGuard || F.anyWide:
		return "dip30+"
	case k["lone_whale_slots"]:
		return "dip27+"
	}
	return ""
}

func newFiltAcc() *FiltAcc {
	return &FiltAcc{shW: map[string]int64{}, shExit: map[int64]*float64{}, shSize: map[int64]float64{}, liveSig: map[int64]string{},
		liveArm: map[int64]fArm{}, kind: map[FKey]string{}, deepW: map[int64]bool{}, fills: map[int64]bool{},
		fillAnn: map[FKey]*fFill{}, real: map[FKey]float64{}, armF3: map[FKey]*fF3{}, log35: map[FKey]*fLog35{}, moves: map[int64]*FMove{},
		bdWin: map[FKey]*fWithWin{}, shCur: map[int64]int{}, blWin: map[FKey]*fWithWin{}, skipSig: map[string]bool{},
		liveCur: map[int64]int{}, liveSigA: map[string]int{}, rs: newRuleState(), fillObj: map[FKey]map[string]any{}, raSh: map[FKey]fRaSh{}}
}

var (
	fDropKey  = []byte(`"drop":`)
	fWKey     = []byte(`"w":`)
	fEvPrefix = []byte("presend_")
	fMoveKey  = []byte(`"move":`)
	fQ3aKey   = []byte(`"quiet3a":`)
	dryTrue   = []byte(`"dry":true`)
	raShSrc   = []byte(`"src":"rearm_skip_shadow"`)
)

// feed takes one record (ev = its "ev"); only the presend_* records the table uses.
func (F *FiltAcc) feed(ev, line []byte) {
	if ix, ok := ruleEvs[string(ev)]; ok { // v4: a registry rule's own records
		var o map[string]any
		if json.Unmarshal(line, &o) == nil {
			F.ver++
			for _, i := range ix {
				LogRules[i].Feed(F.rs, string(ev), o)
			}
			if string(ev) == "presend_live_fpnb_strict" { // v5: the strict verdict's mode on each record
				if b, ok := o["live"].(bool); ok {
					F.setMode("fpnb_strict", map[bool]string{true: "live", false: "log"}[b])
				}
			}
		}
		return
	}
	if !bytes.HasPrefix(ev, fEvPrefix) {
		// dip73: an RA skip shadow's paper (log only; the window = the skipped re-arm window on RA's rules)
		if string(ev) == "paper_window" && bytes.Contains(line, raShSrc) {
			var r struct {
				Mint   string    `json:"mint"`
				Window []int64   `json:"window"`
				ENet   *float64  `json:"e_net"`
				F      *float64  `json:"f"`
				Skip   string    `json:"skip"`
				Sample *float64  `json:"sample"`
			}
			if json.Unmarshal(line, &r) == nil && len(r.Window) == 2 && r.ENet != nil {
				x := fRaSh{net: *r.ENet / 1e9, skip: r.Skip, sample: 1}
				if r.F != nil {
					x.f = *r.F
				}
				if r.Sample != nil && *r.Sample > 0 {
					x.sample = *r.Sample
				}
				F.raSh[FKey{r.Window[0], r.Mint}] = x
				F.ver++
			}
			return
		}
		if string(ev) == "run_end" && bytes.Contains(line, []byte(`"pause_window"`)) { // v5 (dip47): the run's pause skips
			var r struct {
				PL *struct {
					Skips map[string]int64 `json:"skips"`
				} `json:"presend_live"`
			}
			if json.Unmarshal(line, &r) == nil && r.PL != nil {
				if n, ok := r.PL.Skips["pause_window"]; ok {
					F.pauseEnd, F.pauseAny = n, true
					F.ver++
				}
			}
		}
		if string(ev) == "run_start" { // v5: the dip43 A4 / A6 / A10 modes at the start
			var d struct {
				PL *struct {
					D43 map[string]any `json:"dip43"`
				} `json:"presend_live"`
			}
			if json.Unmarshal(line, &d) == nil && d.PL != nil {
				F.d43Modes(d.PL.D43)
			}
		}
		if string(ev) == "run_start" { // dip37: the run's ledger / A/B / HYBRID-2 flags (its rows from the start)
			var keys struct {
				PL map[string]json.RawMessage `json:"presend_live"`
			}
			if json.Unmarshal(line, &keys) == nil && keys.PL != nil {
				F.plKeys = map[string]bool{}
				for k := range keys.PL {
					F.plKeys[k] = true
				}
				F.ver++
			}
			var r struct {
				PL *struct {
					Wh  *string `json:"wh_loss"`
					Hl  *string `json:"holder_loss"`
					Fab any     `json:"fee_ab"`
					M2  any     `json:"m2seen"`
					Ctl *string `json:"ledger_control"`
					Sh  any     `json:"fpnb_stale_hold"`
					S2  *string `json:"skip2_live"`
				} `json:"presend_live"`
			}
			if json.Unmarshal(line, &r) == nil && r.PL != nil {
				pl := r.PL
				F.whOn, F.hlOn = pl.Wh != nil, pl.Hl != nil
				F.whMean = pl.Wh != nil && strings.Contains(*pl.Wh, "mean")
				if pl.S2 != nil && *pl.S2 != "off" {
					F.s2Live = true
				}
				if F.whOn || F.hlOn || pl.Fab != nil || pl.M2 != nil || pl.Ctl != nil || pl.Sh != nil || pl.S2 != nil {
					F.d37, F.modeWh, F.modeHl = true, true, true
					F.ver++
				}
			}
		}
		if string(ev) == "run_start" && bytes.Contains(line, fQ3aKey) { // QUIET3-A live: its log row can never fire
			var r struct {
				PL *struct {
					Q3a any `json:"quiet3a"`
				} `json:"presend_live"`
			}
			if json.Unmarshal(line, &r) == nil && r.PL != nil && fTruthy(r.PL.Q3a) && !F.q3Live {
				F.q3Live = true
				F.ver++
			}
		}
		return
	}
	switch string(ev) {
	case "presend_live_filter_state": // v5 (dip47): the modes of every switchable filter
		if !F.d47 {
			F.d47 = true
			F.ver++
		}
		var r struct {
			State map[string]any `json:"state"`
		}
		if json.Unmarshal(line, &r) == nil {
			for k, v := range r.State {
				if x, ok := v.(string); ok {
					F.setMode(k, x)
				}
			}
		}
		return
	case "presend_live_dip43": // v5: the dip43 config (A4 / A6 / A10 modes at the start)
		var r struct {
			Cfg map[string]any `json:"cfg"`
		}
		if json.Unmarshal(line, &r) == nil {
			F.d43Modes(r.Cfg)
		}
		return
	case "presend_live_rival_gate": // v5 (dip49): a T2 window's rival-gate summary; live withheld windows
		var r struct {
			W        int64           `json:"w"`
			Mint     string          `json:"mint"`
			Withheld int64           `json:"withheld"`
			T        json.RawMessage `json:"t"`
		}
		if json.Unmarshal(line, &r) == nil && r.Withheld > 0 {
			F.rgWin = append(F.rgWin, fGateWin{k: FKey{r.W, r.Mint}, kind: "T2", t: rawInt(r.T)})
			F.ver++
		}
		return
	case "presend_live_rearm_fleet": // v5 (dip47): a re-arm window's fleet summary; live withheld windows
		var r struct {
			W        int64           `json:"w"`
			Mint     string          `json:"mint"`
			Mode     string          `json:"mode"`
			Withheld int64           `json:"withheld"`
			T        json.RawMessage `json:"t"`
		}
		if json.Unmarshal(line, &r) == nil && r.Withheld > 0 {
			F.rfWin = append(F.rfWin, fGateWin{k: FKey{r.W, r.Mint}, kind: "RA", t: rawInt(r.T)})
			F.ver++
		}
		return
	case "presend_disarm": // the shadow window's end: its price move (11-03+) and row c's armed slots (the paper partition's try cost)
		var r struct {
			W    *int64 `json:"w"`
			Move *FMove `json:"move"`
			Rows *struct {
				C *struct {
					Armed bool    `json:"armed"`
					Slots float64 `json:"slots"`
				} `json:"c"`
			} `json:"rows"`
		}
		if json.Unmarshal(line, &r) != nil || r.W == nil {
			return
		}
		F.ver++
		if r.Move != nil {
			F.moves[*r.W] = r.Move
		}
		if r.Rows != nil && r.Rows.C != nil && r.Rows.C.Armed {
			if i, ok := F.shCur[*r.W]; ok {
				F.shArms[i].slots, F.shArms[i].hasSlots = int64(r.Rows.C.Slots), true
			}
		}
		return
	case "presend_wide_arm": // dip30+: the wide shadow (the build inference)
		if !F.anyWide {
			F.anyWide = true
			F.ver++
		}
		return
	case "presend_live_botdepth_withheld", "presend_live_blocklist_withheld": // dip39 / dip36: one withheld send, grouped by window
		var r struct {
			W    *int64          `json:"w"`
			Mint string          `json:"mint"`
			Kind string          `json:"kind"`
			T    json.RawMessage `json:"t"`
		}
		if json.Unmarshal(line, &r) != nil {
			return
		}
		F.ver++
		w := noW
		if r.W != nil {
			w = *r.W
		}
		k := FKey{w, r.Mint}
		win, ord, held := F.bdWin, &F.bdOrd, &F.bdHeld
		if string(ev) == "presend_live_blocklist_withheld" {
			win, ord, held = F.blWin, &F.blOrd, &F.blHeld
		}
		*held++
		x := win[k]
		if x == nil {
			x = &fWithWin{kind: F.laneOf(k, r.Kind), t: rawInt(r.T)} // T2 / RA / SCH (dip69)
			win[k] = x
			*ord = append(*ord, k)
		}
		x.n++
		return
	case "presend_attempt": // by substring (many): the tries per window (v4 paper partition); a T2 try at the deeper limit (drop > 0.125)
		w := noW
		if j := bytes.LastIndex(line, fWKey); j >= 0 {
			if x, ok := numAfter(line[j:], `"w":`); ok {
				w = x
			}
		}
		F.ver++
		if !bytes.Contains(line, dryTrue) {
			if i, ok := F.liveCur[w]; ok { // the latest live arm with this w (window ids restart with the engine)
				F.liveSent[i]++
			}
		}
		if !bytes.Contains(line, fDropKey) {
			return
		}
		// dip73 fix (lead 10 Dec, sniper-raskip-1210 FINDINGS 3): only a T2 try (no "kind": re-arm / MC1 / PF1 / SCH / LC tries carry one)
		// and its TOP-LEVEL "drop" (the deeper limit's); an MC1 try's nested {"mc1": {"drop": tier}} made r129's "175 windows" (MC1's)
		var dt struct {
			Kind *string  `json:"kind"`
			Drop *float64 `json:"drop"`
		}
		if json.Unmarshal(line, &dt) != nil || dt.Kind != nil || dt.Drop == nil || !(*dt.Drop > 0.125) {
			return
		}
		if !F.deepW[w] {
			F.deepW[w] = true
			F.deepOrd = append(F.deepOrd, w)
		}
		return
	case "presend_arm", "presend_exit", "presend_fill", "presend_live_skip", "presend_live_arm", "presend_live_fill",
		"presend_live_realized", "presend_live_fam", "presend_live_fpnb", "presend_live_fpnb_window":
	case "presend_live_fpnb_withheld": // dip36 live gate: one withheld send (counted only)
		F.ver++
		F.fpHeld++
		if bytes.Contains(line, []byte(`"stale":true`)) { // dip37 --presend-fpnb-stale-hold
			F.fpStale++
		}
		return
	case "presend_live_ledger_mode": // dip37: the control file's modes (a good read only); dip37b: the SKIP-2 gate's
		if bytes.Contains(line, []byte(`"pause_window":"o`)) { // v5 (dip47): the pause window's off record counts the arms it skipped
			var p struct {
				PW      string `json:"pause_window"`
				Skipped *int64 `json:"skipped"`
			}
			if json.Unmarshal(line, &p) == nil && (p.PW == "on" || p.PW == "off") {
				F.pauseAny = true
				if p.Skipped != nil {
					F.pauseSkips += *p.Skipped
				}
				F.ver++
			}
		}
		var r struct {
			Ok  bool           `json:"ok"`
			Wh  *string        `json:"whale"`
			Hl  *string        `json:"holder"`
			S2  *string        `json:"skip2"`
			D43 map[string]any `json:"dip43"`
			D47 map[string]any `json:"dip47"`
		}
		if json.Unmarshal(line, &r) == nil && r.Ok {
			// v5 fix: only the keys the record has (a dip46 / dip47 / pause record has no whale / holder key: it changes neither)
			if r.Wh != nil {
				F.modeWh = *r.Wh != "log"
				F.setMode("whale", *r.Wh)
			}
			if r.Hl != nil {
				F.modeHl = *r.Hl != "log"
				F.setMode("holder", *r.Hl)
			}
			if r.S2 != nil {
				F.s2Live = *r.S2 != "off"
			}
			for k, v := range r.D43 {
				if x, ok := v.(string); ok {
					F.setMode(k, x)
				}
			}
			for k, v := range r.D47 {
				if x, ok := v.(string); ok {
					F.setMode(k, x)
				}
			}
			F.ver++
		}
		return
	case "presend_live_skip2_withheld": // dip37b the SKIP-2 live gate: one withheld send (counted only)
		F.ver++
		F.s2Live = true
		F.s2Held++
		if bytes.Contains(line, []byte(`"stale":true`)) {
			F.s2Stale++
		}
		return
	default:
		return
	}
	var r fRec
	if err := json.Unmarshal(line, &r); err != nil {
		var te *json.UnmarshalTypeError
		if !errors.As(err, &te) { // a wrong type skips that field only (the rest decoded); bad JSON skips the record
			return
		}
	}
	F.ver++
	w := r.w()
	switch r.Ev {
	case "presend_arm":
		F.shCur[w] = len(F.shArms)
		F.shArms = append(F.shArms, fShArm{sig: r.Sig, w: w})
		F.shW[r.Sig] = w
	case "presend_exit":
		if r.Row != nil && *r.Row == "c" {
			var p *float64 // Python d.get("net_cheap", d.get("pnl", 0.0)): a key present as null is None
			if len(r.NetCheap) > 0 {
				if x, ok := rawFloat(r.NetCheap); ok {
					p = &x
				}
			} else if x, ok := rawFloat(r.Pnl); ok {
				p = &x
			} else if len(r.Pnl) == 0 {
				z := 0.0
				p = &z
			}
			F.shExit[w] = p
			if i, ok := F.shCur[w]; ok {
				F.shArms[i].exit = p
			}
		}
	case "presend_fill":
		if (r.Row == nil || *r.Row == "c") && r.Entry != nil {
			if _, ok := F.shSize[w]; !ok {
				s := 0.0
				if r.Entry.SolIn != nil {
					s = *r.Entry.SolIn / 1e9
				}
				F.shSize[w] = s
				if !F.hasSh0 {
					F.shSize0, F.hasSh0 = s, true
				}
			}
		}
	case "presend_live_skip":
		if (r.Kind != nil && *r.Kind == "rearm") || r.Trig == nil {
			if r.Kind != nil && *r.Kind == "rearm" {
				F.raSkips++
				n0 := len(F.skips)
				defer func() { // dip73: the dump slot on this skip's entry (its RA skip shadow's key)
					ds := int64(-1)
					if r.Dump != nil && r.Dump.Slot != nil {
						ds = *r.Dump.Slot
					}
					for i := n0; i < len(F.skips); i++ {
						F.skips[i].dslot = ds
					}
				}()
				// dip73: FLEETSHIELD's re-arm skips (their own row once the run has RA skip shadows)
				if r.Why != nil && *r.Why == "rearm_fleet_fp" {
					F.raFleet = append(F.raFleet, fSkip{why: "rearm_fleet_fp", mint: r.Mint, t: rawInt(r.T), ra: true, dslot: -1})
					if r.Dump != nil && r.Dump.Slot != nil {
						F.raFleet[len(F.raFleet)-1].dslot = *r.Dump.Slot
					}
				}
				// dip89: BUNDLEBAIT's re-arm skips (their own LIVE rows)
				if r.Why != nil && (*r.Why == "rearm_bundlebait" || *r.Why == "rearm_bundlebait_b") {
					x := fSkip{why: *r.Why, mint: r.Mint, ra: true, dslot: -1}
					if r.Dump != nil {
						x.t = rawInt(r.Dump.T)
						if r.Dump.Slot != nil {
							x.dslot = *r.Dump.Slot
						}
					}
					F.raBB = append(F.raBB, x)
				}
				// dip36: the re-arm's blocklist skips go in the LIVE "blocklist" row (counted; no paper outcome)
				if r.Why != nil && *r.Why == "rearm_blocklist" && r.Dump != nil {
					F.skips = append(F.skips, fSkip{why: "blocklist", sig: "", mint: r.Mint, t: rawInt(r.Dump.T), ra: true})
				}
				// dip37: the re-arm's whale-ledger skips (the dumper's loss history): their own LIVE row; the holder ledger's re-arm skips go in
				// the "holder_loss" row (counted; no shadow window)
				if r.Why != nil && *r.Why == "rearm_wh_loss" && r.Dump != nil {
					F.skips = append(F.skips, fSkip{why: "rearm_wh_loss", sig: "", mint: r.Mint, t: rawInt(r.Dump.T), ra: true})
				}
				if r.Why != nil && *r.Why == "rearm_holder_loss" && r.Dump != nil {
					F.skips = append(F.skips, fSkip{why: "holder_loss", sig: "", mint: r.Mint, t: rawInt(r.Dump.T), ra: true})
				}
				// dip37: the re-arm's HYBRID-2 m2_unseen gate skips
				if r.Why != nil && *r.Why == "rearm_m2_unseen" && r.Dump != nil {
					F.skips = append(F.skips, fSkip{why: "m2_unseen", sig: "", mint: r.Mint, t: rawInt(r.Dump.T), ra: true})
				}
				// v5 (dip48): the re-arm lane of the fresh-holders skip (counted; no shadow window)
				if r.Why != nil && *r.Why == "fresh_holders" {
					var t int64
					if r.Dump != nil {
						t = rawInt(r.Dump.T)
					}
					F.skips = append(F.skips, fSkip{why: "fresh_holders", sig: "", mint: r.Mint, t: t, ra: true})
				}
				// v5 (dip47): the re-arm cap per mint (counted; a re-arm has no shadow window)
				if r.Why != nil && *r.Why == "rearm_cap" {
					var t int64
					if r.Dump != nil {
						t = rawInt(r.Dump.T)
					}
					F.skips = append(F.skips, fSkip{why: "rearm_cap", sig: "", mint: r.Mint, t: t, ra: true})
				}
			}
			return
		}
		why := "?"
		if r.Why != nil && *r.Why != "" {
			why = *r.Why
		}
		if why == "fanout" { // v5: the LIVE fan-out row (the registry's LOG row has the key "fanout")
			why = "fanout_live"
		}
		F.skips = append(F.skips, fSkip{why: why, sig: r.Trig.Sig, mint: r.Trig.Mint, t: rawInt(r.Trig.T)})
		F.skipSig[r.Trig.Sig] = true
		if why == "quiet3_a" {
			F.q3Live = true
		}
	case "presend_live_arm":
		mint := r.Mint
		if mint == "" && r.Trig != nil {
			mint = r.Trig.Mint
		}
		k := FKey{w, mint}
		kd := "t2"
		if r.Kind != nil {
			kd = *r.Kind
		}
		F.kind[k] = kd
		F.liveCur[w] = len(F.liveSent)
		F.liveSent = append(F.liveSent, 0)
		if kd == "t2" && r.Trig != nil {
			F.liveSigA[r.Trig.Sig] = F.liveCur[w]
		}
		if r.F3 != nil {
			F.armF3[k] = r.F3
		}
		if r.WhSumHit != nil || r.WhWould != nil || r.HlWould != nil { // dip37 the ledgers' verdicts on the arm
			x := F.l35(k)
			if F.whMean {
				x.whOther = r.WhSumHit != nil && *r.WhSumHit
			} else {
				x.whOther = r.WhMeanHit != nil && *r.WhMeanHit
			}
			x.whWould = r.WhWould != nil && *r.WhWould
			x.hlWould = r.HlWould != nil && *r.HlWould
		}
		if len(r.BlWould) > 0 && string(r.BlWould) != "null" { // dip78 RA blocklist in log mode
			var b struct {
				Wallet, Role, Why string
				Pct               float64
			}
			_ = json.Unmarshal(r.BlWould, &b)
			F.anyBlRa = true
			x := F.l35(k)
			x.blRa = true
			x.blRaWhy = fmt.Sprintf("listed %s %s (%.2f%%): %s", b.Role, shortW(b.Wallet), b.Pct, b.Why)
		}
		if r.H2Keep != nil { // dip37 HYBRID-2 (log only)
			F.anyH2 = true
			x := F.l35(k)
			x.h2 = !*r.H2Keep
			x.h2Why = fmt.Sprintf("HYBRID-2: %.0f M2-scored dumps before the trigger, m2max %.3f", fz(r.Nd), fz(r.M2max))
		}
		if r.Eqgrp != nil || r.Cr != nil {
			x := F.l35(k)
			if r.Eqgrp != nil {
				F.anyEq = true
				x.eq = r.Eqgrp.Flag
				x.eqWhy = fmt.Sprintf("%.0f equal holders ~%.2f%% each (sum %.1f%%)", fz(r.Eqgrp.N), fz(r.Eqgrp.Pct), fz(r.Eqgrp.Sum))
			}
			if r.Cr != nil {
				F.anyCrLog = true
				x.cr = r.Cr.Would != nil && *r.Cr.Would == "loss"
				x.crWhy = fmt.Sprintf("creator's earlier positions %.0f, realized %+.3f SOL", fz(r.Cr.N), fz(r.Cr.Sum))
			}
		}
		if kd == "t2" && r.Trig != nil {
			F.liveSig[w] = r.Trig.Sig
			F.liveArm[w] = fArm{mint: mint, t: rawInt(r.Trig.T)}
			if !F.hasSize {
				sp := 0.0
				if r.Spend != nil {
					sp = *r.Spend / 1e9
				}
				if sp != 0 {
					F.liveSize, F.hasSize = sp, true
				}
			}
		}
		if a := parseAnn(r.Ann); a != nil {
			F.anyAnn = true
			ev := fLedgerEv{arm: true, k: k, hasAnn: true, truthy: annTruthy(r.Ann)}
			if a.Creator != nil {
				ev.creator = *a.Creator
			}
			if a.CrPct != nil {
				ev.crPct = *a.CrPct
			}
			F.ledger = append(F.ledger, ev)
		}
	case "presend_live_fam": // dip35: the bundle family read at the arm (may land after the fill: keyed like the arm)
		if r.FamErr != nil && *r.FamErr != "" {
			return
		}
		F.anyFam = true
		x := F.l35(FKey{w, r.Mint})
		x.fam = r.Hit != nil && *r.Hit
		x.famWhy = fmt.Sprintf("fam %.1f%% (create-slot %.1f%%, %.0f transfer-fed wallets)", fz(r.Fam), fz(r.CsPct), fz(r.RecvN))
	case "presend_live_fpnb_window": // dip36 live gate: a window's end with its withheld sends
		if r.Withheld != nil && *r.Withheld > 0 {
			k := F.laneOf(FKey{w, r.Mint}, strOrEmpty(r.Kind))
			F.fpWin = append(F.fpWin, fGateWin{k: FKey{w, r.Mint}, kind: k, withheld: int(*r.Withheld), filled: r.Filled != nil && *r.Filled, t: rawInt(r.T)})
		}
		if r.S2Withheld != nil && *r.S2Withheld > 0 { // dip37b: the SKIP-2 gate's windows
			k := F.laneOf(FKey{w, r.Mint}, strOrEmpty(r.Kind))
			F.s2Win = append(F.s2Win, fGateWin{k: FKey{w, r.Mint}, kind: k, withheld: int(*r.S2Withheld), filled: r.Filled != nil && *r.Filled, t: rawInt(r.T)})
		}
	case "presend_live_fpnb": // dip36: FP-NOBOT's score at the send that decided the fill (stage "fill"; keyed like the arm)
		if r.Stage == nil || *r.Stage != "fill" || r.Score == nil {
			return
		}
		F.anyFpnb = true
		x := F.l35(FKey{w, r.Mint})
		if r.Skip2 != nil && r.Skip2.Score != nil && !x.skip2Set {
			F.anySkip2 = true
			x.skip2Set = true
			x.skip2 = r.Skip2.Skip != nil && *r.Skip2.Skip
			x.skip2Why = fmt.Sprintf("skip2 score %.3f vs %.3f", fz(r.Skip2.Score), fz(r.Skip2.Thr))
		}
		if x.fpnbSet { // a second fill of the position: the first one decided it
			return
		}
		x.fpnbSet = true
		x.fpnb = r.Block != nil && *r.Block
		k := "?"
		if r.Kind != nil {
			k = *r.Kind
		}
		x.fpnbWhy = fmt.Sprintf("no-bot score %.3f vs %.3f (%s)", fz(r.Score), fz(r.Thr), k)
	case "presend_live_fill":
		F.fills[w] = true
		k := FKey{w, r.Mint}
		if _, ok := F.fillAnn[k]; !ok {
			a := parseAnn(r.Ann)
			if a != nil {
				F.anyAnn = true
				if a.guard() != nil {
					F.anyGuard = true
				}
			} else {
				a = &fAnn{}
			}
			F.fillAnn[k] = &fFill{k: k, ann: a, deep: fTruthy(r.Deep), t: rawInt(r.T)}
			F.fillOrd = append(F.fillOrd, k)
			var fo map[string]any
			if json.Unmarshal(line, &fo) == nil {
				F.fillObj[k] = fo
			}
			if b := r.Botdepth; b != nil && b.Mode != nil && *b.Mode == "log" { // dip39: the gate in log mode at the filling attempt
				F.anyBdLg = true
				x := F.l35(k)
				x.bd = b.Block != nil && *b.Block
				x.bdWhy = fmt.Sprintf("bot depth %.0f listed bots in %.0f slots (min %.0f)", fz(b.N), fz(b.Slots), fz(b.Min))
			}
			if c := r.Crowdexit2; c != nil { // dip79: the wide set's verdict at the fill
				F.anyCx2 = true
				x := F.l35(k)
				x.cx2 = c.WouldAbort != nil && *c.WouldAbort
				x.cx2Why = fmt.Sprintf("wide set: %.0f of %.0f holders below their floor (abort at %.0f)", fz(c.Below), fz(c.N), fz(c.K))
				if c.KA != nil && fz(c.KA) > 0 {
					x.cx2Why += fmt.Sprintf(", %.0f of the first %.0f (abort at %.0f)", fz(c.BelowA), fz(c.NA), fz(c.KA))
				}
				if c.By != nil && *c.By == "a" {
					x.cx2Why += ": today's rule (group A)"
				}
			}
		}
	case "presend_live_realized":
		k := FKey{w, r.Mint}
		p, _ := rawFloat(r.Pnl)
		p /= 1e9
		if _, ok := F.real[k]; !ok {
			F.realOrd = append(F.realOrd, k)
		}
		F.real[k] = p
		F.ledger = append(F.ledger, fLedgerEv{k: k, pnl: p})
	}
}

// floatAt parses the number at the start of b (JSON).
func floatAt(b []byte) (float64, bool) {
	j := 0
	for j < len(b) && (b[j] == '-' || b[j] == '+' || b[j] == '.' || b[j] == 'e' || b[j] == 'E' || (b[j] >= '0' && b[j] <= '9')) {
		j++
	}
	f, err := strconv.ParseFloat(string(b[:j]), 64)
	return f, err == nil
}

func rawInt(r json.RawMessage) int64 {
	if len(r) == 0 {
		return 0
	}
	if i, err := strconv.ParseInt(string(r), 10, 64); err == nil {
		return i
	}
	f, _ := strconv.ParseFloat(string(r), 64)
	return int64(f)
}

// fTruthy is Python's bool() of a value decoded by encoding/json (numbers as float64).
func fTruthy(v any) bool {
	if f, ok := v.(float64); ok {
		return f != 0
	}
	return Truthy(v)
}

func rawFloat(r json.RawMessage) (float64, bool) {
	if len(r) == 0 || string(r) == "null" {
		return 0, false
	}
	f, err := strconv.ParseFloat(string(r), 64)
	return f, err == nil
}

func parseAnn(r json.RawMessage) *fAnn {
	if len(r) == 0 || string(r) == "null" {
		return nil
	}
	var a fAnn
	if json.Unmarshal(r, &a) != nil {
		return nil
	}
	return &a
}

func annTruthy(r json.RawMessage) bool {
	s := strings.TrimSpace(string(r))
	return s != "{}" && s != "" && s != "null"
}

func (F *FiltAcc) crLiveSkips() int {
	n := 0
	for _, s := range F.skips {
		if s.why == "cr_loss" {
			n++
		}
	}
	return n
}

func (F *FiltAcc) l35(k FKey) *fLog35 {
	x := F.log35[k]
	if x == nil {
		x = &fLog35{}
		F.log35[k] = x
	}
	return x
}

func fz(p *float64) float64 { // Python (x or 0)
	if p == nil {
		return 0
	}
	return *p
}

// GroupRisk: the group-risk rule (the engine's ann.grp_block when logged, else several holders that each look like
// the safe sell timer's risky holder (>= 5 holds at risk, hz3 >= 0.3) summed >= 6% at landing).
func (a *fAnn) GroupRisk() bool {
	if len(a.GrpBlock) > 0 {
		var v any
		_ = json.Unmarshal(a.GrpBlock, &v)
		return fTruthy(v)
	}
	s := 0.0
	for _, h := range a.Holders {
		if fz(h.Risk) >= 5 && fz(h.Hz3) >= 0.3 {
			s += fz(h.Pct)
		}
	}
	return s >= 6.0
}

// HolderClock: the holder clock (approx): a holder >= 6% with >= 5 holds and h3 >= 0.3.
func (a *fAnn) HolderClock() bool {
	for _, h := range a.Holders {
		if fz(h.Pct) >= 6 && fz(h.N) >= 5 && fz(h.H3) >= 0.3 {
			return true
		}
	}
	return false
}

// ------------------------------------------------------------------------------------------------- the report

// FiltRow is one filter's line of the table (SOL).
type FiltRow struct {
	Key, Name, Type, Note string // Type "LIVE" | "LOG"
	NA                    bool   // the run does not log this rule (the landing guard before dip30): n/a, not 0
	Blocked, WinN, LoseN  int
	WinSol, LoseSol       float64
	// v4 (11-11) CALIBRATED: a LIVE paper-scored row's windows through the gatecheck calibration (calib.go): expected live
	// P&L per window; W / L by the calibrated sign (Cal = the row has calibrated values; LOG rows are real fills: never)
	Cal                   bool
	CalWinN, CalLoseN     int
	CalWinSol, CalLoseSol float64
}

// CalNet: what the filter saved by the calibrated values (Net's sign convention).
func (r FiltRow) CalNet() float64 {
	if r.CalWinN+r.CalLoseN == 0 {
		return 0
	}
	return -(r.CalWinSol + r.CalLoseSol)
}

// ShownNet: the net the table leads with: calibrated for a calibrated LIVE row, else the row's own (paper / real).
func (r FiltRow) ShownNet() float64 {
	if r.Cal {
		return r.CalNet()
	}
	return r.Net()
}

// Net is what the filter saved (> 0) or cost (< 0): minus what its blocks would have made.
func (r FiltRow) Net() float64 {
	if r.WinN+r.LoseN == 0 {
		return 0
	}
	return -(r.WinSol + r.LoseSol)
}

// FiltItem is one blocked / skipped item (the skip list). A LIVE item is one skip / refusal (one filter); a LOG item is
// one real fill with EVERY log rule that would have blocked it (Rules / Names, in the table's order).
type FiltItem struct {
	T        int64 // ns (0 = unknown)
	Live     bool
	Filter   string   // the row's Key (a LOG item: its first rule)
	Name     string   // the filter's name (a LOG item: every rule's, comma separated)
	Rules    []string // the rows' Keys that blocked it
	Names    []string // their short names (the list)
	GuardPct float64  // a LOG item caught by the landing guard: the set's holdings at landing (%)
	Kind     string   // "T2" | "RA"
	Mint     string
	W        int64
	Scored   bool     // a value: the shadow window filled (LIVE) / the fill realized (LOG)
	Sol      float64  // would-have P&L (LIVE: paper at the live size; LOG: the real P&L)
	Sig      string   // LIVE: the trigger's key for the unique totals (its sig; "w<N>" for a window with no logged trigger)
	Why      []string // LOG: each rule's reason numbers, parallel to Rules ("holder 5ThrZRSQ 7.5%, hz3 0.91")
	Move     *FMove   // LIVE: the shadow window's price move (nil = no shadow window or the record has no "move")
	Cal      bool     // v4: a scored LIVE item with a calibrated value
	CalSol   float64  // its expected live P&L (calib.go)
}

// Info is the flagged-by line: every rule that would have blocked the fill with its reason numbers, e.g. "safe sell
// timer (holder 5ThrZRSQ 7.5%, hz3 0.91) . group risk (11.1% = 5ThrZRSQ 7.5% + 85YwZaQa 3.6%)". The dot in Trades, the
// x key and the Filters list all read this one item.
func (it FiltItem) Info() string {
	parts := make([]string, len(it.Rules))
	for i, r := range it.Rules {
		nm := r
		if i < len(it.Names) {
			nm = it.Names[i]
		}
		parts[i] = nm
		if i < len(it.Why) && it.Why[i] != "" {
			parts[i] += " (" + it.Why[i] + ")"
		}
	}
	return strings.Join(parts, " \u00b7 ")
}

// FiltTotal sums rows of one type.
type FiltTotal struct {
	Blocked, WinN, LoseN int
	WinSol, LoseSol, Net float64
}

// FiltReport is the table, the deeper limit's gain and the item list.
type FiltReport struct {
	Any         bool // the run has something to show
	Rows        []FiltRow
	NReal       int
	RealSum     float64
	Seed        string // the bad-creator seed file used ("" = none: this run's fills only)
	SeedN       int
	Deep        bool    // the deeper limit ran (a T2 try at drop > 0.125)
	DeepWindows int     // T2 windows that ran deep
	DeepFills   int     // fills marked deep
	DeepReal    float64 // their real P&L
	DeepRealN   int     // of them realized
	DeepPaper   float64 // their shadow paper (0 where the shadow did not fill)
	DeepPaperN  int     // of them with a shadow fill
	DeepGain    float64 // real - paper over the realized deep T2 fills
	DeepRAN     int     // realized deep re-arm fills (no shadow: not in the gain)
	DeepRAReal  float64
	DeepNet     float64 // the deeper limit's blocks net + the gain
	RearmSkips  int64
	Live, Log   FiltTotal // the plain sums of the rows (a trigger / fill counted once per row that has it)
	// the unique totals (owner 10-31): LiveU = each skipped / refused trigger once (by trigger sig), LogU = each real
	// fill once (any LOG rule), All = both (disjoint: a skipped trigger never became a fill)
	LiveU, LogU, All FiltTotal
	// v4 (11-11): the calibration used (nil = off: DIPMON_V3, --calib none) and the unique totals with the LIVE side calibrated
	Calib                   *Calib
	LiveUCal, AllCal        FiltTotal
	DeepGainCal, DeepNetCal float64   // the deeper limit's gain / NET against the calibrated paper (real - cal(paper)); cal blocks
	deepPapers              []float64 // the realized deep T2 fills' shadow paper (the ones with a shadow fill)
	LiveDup, LogDup         int       // row entries the unique totals folded away (sum of the rows - unique)
	LogMulti                int       // real fills flagged by 2+ LOG rules
	Items                   []FiltItem
	byFill                  map[FKey]int
	LiveSize                float64
	HasLiveSize             bool
	HasGuard                bool // the run logs the landing guard (dip30+)
	Q3Live                  bool // QUIET3-A ran live: its LOG row (q3a) is left out when it marked nothing
}

// LogRuleName: a LOG rule's name in the skip list (no "(new)" / "(approx)").
func LogRuleName(key string) string {
	switch key {
	case "gcr":
		return "bad creator"
	case "st":
		return "SELLTIMER"
	case "ctx85":
		return "CTX85"
	case "q3a":
		return "QUIET3-A"
	case "fresh":
		return "fresh holders"
	case "grp":
		return "GROUPRISK"
	case "hc":
		return "holder clock"
	case "guard":
		return "LANDGUARD"
	case "fpnb":
		return "no-bot filter"
	case "skip2":
		return "skip2 per-send"
	case "h2":
		return "HYBRID-2"
	case "wh_other":
		return "whale other rule"
	case "wh_logmode":
		return "whale loss (log)"
	case "hl_logmode":
		return "holder loss (log)"
	case "bl_rearm":
		return "RA blocklist (log)"
	case "cx2":
		return "CROWDEXIT2 (log)"
	case "botdepth":
		return "bot depth"
	}
	if r := LogRuleOf(key); r != nil {
		return r.Short
	}
	return key
}

// Has: the item was blocked by the rule / filter with key k.
func (it FiltItem) Has(k string) bool {
	for _, r := range it.Rules {
		if r == k {
			return true
		}
	}
	return it.Filter == k
}

// Row returns the row with key k.
func (r *FiltReport) Row(k string) (FiltRow, bool) {
	for _, x := range r.Rows {
		if x.Key == k {
			return x, true
		}
	}
	return FiltRow{}, false
}

type seedEnt struct {
	N   float64 `json:"n"`
	Sum float64 `json:"sum"`
}

var (
	seedCache   = map[string]map[string][2]float64{}
	seedCacheMt = map[string]int64{}
)

// LoadGcrSeed reads a ledger seed ({creator: {n, sum}}); nil when unreadable. Cached by path + mtime.
func LoadGcrSeed(path string) map[string][2]float64 {
	st, err := os.Stat(path)
	if err != nil {
		return nil
	}
	if m, ok := seedCache[path]; ok && seedCacheMt[path] == st.ModTime().UnixNano() {
		return m
	}
	b, err := os.ReadFile(path)
	if err != nil {
		return nil
	}
	var raw map[string]seedEnt
	if json.Unmarshal(b, &raw) != nil {
		return nil
	}
	m := make(map[string][2]float64, len(raw))
	for c, d := range raw {
		m[c] = [2]float64{d.N, d.Sum}
	}
	seedCache[path], seedCacheMt[path] = m, st.ModTime().UnixNano()
	return m
}

// ResolveGcrSeed: the seed path to use: explicit ("none" = no seed), else the first default that exists.
func ResolveGcrSeed(explicit string) string {
	if explicit == "none" {
		return ""
	}
	if explicit != "" {
		return explicit
	}
	for _, p := range GcrSeedDefaults {
		if _, err := os.Stat(p); err == nil {
			return p
		}
	}
	return ""
}

var liveFilters = []struct{ why, name string }{{"quiet", "QUIET"}, {"create_slot", "create-slot skip"}, {"young_age", "age-1 skip"},
	{"lone_whale", "10-sec skip"}}

// optLiveFilters: dip31/32 skips, shown only when the run made one (older runs' tables unchanged).
var optLiveFilters = []struct{ why, name string }{{"breaker", "circuit breaker"}, {"cr_loss", "creator loss (T2)"}, {"cr_unfollowed", "creator unfollowed (T2)"}, {"quiet3_a", "QUIET3-A (live)"},
	{"blocklist", "blocklist"}}

// d37LiveFilters: dip37's LIVE skips (shown with the others from the start in a dip37 run, else only when one fired)
var d37LiveFilters = []struct{ why, name string }{{"wh_loss", "whale loss (T2)"}, {"rearm_wh_loss", "whale loss (re-arm)"}, {"holder_loss", "holder loss (T2 / re-arm)"},
	{"m2_unseen", "M2 unseen"}}

// modeKeys: the switchable filters whose mode the rows follow (filter-state / control-key names).
var modeKeys = map[string]bool{"mint_ledger": true, "fanout": true, "fpnb_strict": true, "quiet": true, "quiet3a": true, "create_slot": true,
	"young_age": true, "lone_whale": true, "cr_loss": true, "blocklist_arm": true, "breaker": true, "rearm_fleet": true, "grp_t2": true,
	"whale": true, "holder": true, "skip2": true, "fresh_skip": true, "rival_gate": true}

// setMode notes key's mode now ("live" / "log"; anything else is ignored).
func (F *FiltAcc) setMode(key, m string) {
	if !modeKeys[key] || (m != "live" && m != "log") {
		return
	}
	if F.modes == nil {
		F.modes = map[string][]string{}
	}
	h := F.modes[key]
	if len(h) == 0 || h[len(h)-1] != m {
		F.modes[key] = append(h, m)
		F.ver++
	}
}

// modeSeen: whether the filter ran in mode m at some point of the run.
func (F *FiltAcc) modeSeen(key, m string) bool {
	for _, x := range F.modes[key] {
		if x == m {
			return true
		}
	}
	return false
}

// modeTag: " [live]", " [log]", " [log→live]", ... from the run's modes ("" = never recorded).
func (F *FiltAcc) modeTag(key string) string {
	h := F.modes[key]
	if len(h) == 0 {
		return ""
	}
	if len(h) > 3 {
		h = []string{h[0], G.Ell, h[len(h)-1]}
	}
	return " [" + strings.Join(h, G.Arrow) + "]"
}

// logName: a LOG rule's row name: as v4 ("... (log)") when the filter only ever ran in log mode (or no mode is recorded); with
// the run's modes when it ran live ("mint ledger (log) [log→live]" = the would-blocks on fills while it was in log mode).
func (F *FiltAcc) logName(name, key string) string {
	if key == "" || !F.modeSeen(key, "live") {
		return name
	}
	return strings.TrimSuffix(name, " (log)") + " would" + F.modeTag(key)
}

// logNote: a LOG rule's note, with what its fills mean once the filter ran live.
func (F *FiltAcc) logNote(note, key string) string {
	if key == "" || !F.modeSeen(key, "live") {
		return note
	}
	return note + "; the filter ran" + F.modeTag(key) + ": while live it gates T2 only, so these are fills it did not gate (re-arm) or let through"
}

// liveName: a LIVE row's name: as v4 while the filter only ran live; " [log]" / " [live→log]" ... once it ran in log mode.
func (F *FiltAcc) liveName(name, key string) string {
	if key == "" || !F.modeSeen(key, "log") {
		return name
	}
	return name + F.modeTag(key)
}

// liveModeKey: the control key of a LIVE row's skip reason.
var liveModeKey = map[string]string{"quiet": "quiet", "create_slot": "create_slot", "young_age": "young_age", "lone_whale": "lone_whale",
	"breaker": "breaker", "cr_loss": "cr_loss", "cr_unfollowed": "cr_loss", "quiet3_a": "quiet3a", "blocklist": "blocklist_arm",
	"mint_ledger": "mint_ledger", "fanout_live": "fanout", "grp_t2": "grp_t2", "fresh_holders": "fresh_skip", "rgate_live": "rival_gate"}

// d43LiveFilters: dip43's LIVE arm-time skips (A6 mint ledger, A4 fan-out), shown once one fired or the filter ran live.
var d43LiveFilters = []struct{ why, name, key string }{{"mint_ledger", "mint ledger", "mint_ledger"}, {"fanout_live", "fan-out", "fanout"}}

// d47LiveFilters: dip47's LIVE skips (v5), shown once one fired: GRPSIGN's T2 skip at the arm (calibrated paper) and the re-arm cap
var d47LiveFilters = []struct{ why, name string }{{"grp_t2", "group at signing (T2)"}, {"rearm_cap", "re-arm cap"}, {"fresh_holders", "fresh holders (dip48)"}}

// Report computes the table (cached while no record came and the seed is the same).
func (F *FiltAcc) Report(seedPath string, cal *Calib) *FiltReport {
	if F.cache != nil && F.cacheVer == F.ver && F.cacheSeed == seedPath && F.cacheCal == cal {
		return F.cache
	}
	R := F.compute(seedPath)
	if cal != nil && !NoV4 {
		R.calibrate(cal, F.liveSize)
	}
	F.cache, F.cacheVer, F.cacheSeed, F.cacheCal = R, F.ver, seedPath, cal
	return R
}

// calibrate: every scored LIVE item's paper through the calibration (at the live size), the LIVE rows' cal W / L, the
// calibrated unique totals (each trigger once, like LiveU; ALL = that + the LOG side's real fills).
func (R *FiltReport) calibrate(cal *Calib, size float64) {
	R.Calib = cal
	idx := map[string]int{}
	for i := range R.Rows {
		idx[R.Rows[i].Key] = i
	}
	for i := range R.Items {
		it := &R.Items[i]
		if !it.Live || !it.Scored {
			continue
		}
		v, ok := cal.Apply(it.Sol, it.Kind, size)
		if !ok {
			continue
		}
		it.Cal, it.CalSol = true, v
		j, has := idx[it.Filter]
		if !has {
			continue
		}
		row := &R.Rows[j]
		row.Cal = true
		if v > 0 {
			row.CalWinN++
			row.CalWinSol += v
		} else {
			row.CalLoseN++
			row.CalLoseSol += v
		}
	}
	seen := map[string]bool{}
	var t FiltTotal
	for _, it := range R.Items { // the newest first; a trigger counted once (its first calibrated item)
		if !it.Live || !it.Cal {
			continue
		}
		key := it.Sig
		if key == "" {
			key = "item:" + it.Filter + ":" + it.Mint + ":" + strconv.FormatInt(it.T, 10)
		}
		if seen[key] {
			continue
		}
		seen[key] = true
		if it.CalSol > 0 {
			t.WinN++
			t.WinSol += it.CalSol
		} else {
			t.LoseN++
			t.LoseSol += it.CalSol
		}
	}
	t.Blocked = R.LiveU.Blocked
	t.Net = -(t.WinSol + t.LoseSol)
	R.LiveUCal = t
	R.AllCal = FiltTotal{Blocked: t.Blocked + R.LogU.Blocked, WinN: t.WinN + R.LogU.WinN, LoseN: t.LoseN + R.LogU.LoseN,
		WinSol: t.WinSol + R.LogU.WinSol, LoseSol: t.LoseSol + R.LogU.LoseSol}
	R.AllCal.Net = -(R.AllCal.WinSol + R.AllCal.LoseSol)
	if R.Deep { // the deep fills' gain vs the calibrated paper (a shadow that never filled is 0 either way)
		cp := 0.0
		for _, p := range R.deepPapers {
			v, _ := cal.Apply(p, "T2", size)
			cp += v
		}
		R.DeepGainCal = R.DeepReal - cp
		r, _ := R.Row("deeper")
		R.DeepNetCal = r.CalNet() + R.DeepGainCal
	}
}

func (F *FiltAcc) paper(w int64, ok bool) (float64, bool) {
	if !ok {
		return 0, false
	}
	p := F.shExit[w]
	if p == nil {
		return 0, false
	}
	if F.hasSize {
		if s := F.shSize[w]; s != 0 {
			return *p * (F.liveSize / s), true
		}
	}
	return *p, true
}

// raPaper: an RA skip's value from its RA skip shadow (dip73): the paper's expected net (SOL) / its sampling rate, scored when the window
// had a fill chance (as the T2 rows: W/L = the ones that would have filled); no shadow record: unscored (as before)
func (F *FiltAcc) raPaper(s fSkip) (float64, bool) {
	if s.dslot < 0 || len(F.raSh) == 0 {
		return 0, false
	}
	x, ok := F.raSh[FKey{s.dslot + 3, s.mint}]
	if !ok || !(x.f > 0) {
		return 0, false
	}
	return x.net / x.sample, true
}

// RaShadows: the RA skip shadows' windows by skip reason: (windows, with a fill chance, expected net SOL / sample) (dip73)
func (F *FiltAcc) RaShadows() map[string][3]float64 {
	out := map[string][3]float64{}
	for _, x := range F.raSh {
		a := out[x.skip]
		a[0]++
		if x.f > 0 {
			a[1]++
		}
		a[2] += x.net / x.sample
		out[x.skip] = a
	}
	return out
}

// laneOf: a gate record's window as T2 / RA / SCH: the record's own "kind" (the engine writes "rearm" or "T2"), an SCH window known from
// its arm record (dip69: the T2 path's gate records say "T2" for it).
func (F *FiltAcc) laneOf(k FKey, kind string) string {
	if F.kind[k] == "sch" {
		return "SCH"
	}
	return laneKind(kind)
}

func strOrEmpty(s *string) string {
	if s == nil {
		return ""
	}
	return *s
}

// winPaper: a live window's paper value (a T2 window: its trigger's shadow row c at the live size; a re-arm window: none), the
// trigger's key for the unique totals (its sig; "w<N>" without one) and the shadow window's price move.
func (F *FiltAcc) winPaper(w int64, kind string) (float64, bool, string, *FMove) {
	sig, has := F.liveSig[w]
	tsig := sig
	if !has {
		tsig = fmt.Sprintf("w%d", w)
	}
	if kind != "T2" || !has {
		return 0, false, tsig, nil
	}
	sw, inSh := F.shW[sig]
	if !inSh {
		return 0, false, tsig, nil
	}
	v, ok := F.paper(sw, true)
	return v, ok, tsig, F.moves[sw]
}

func (F *FiltAcc) compute(seedPath string) *FiltReport {
	R := &FiltReport{RearmSkips: F.raSkips, LiveSize: F.liveSize, HasLiveSize: F.hasSize}
	// the bad-creator ledger, replayed in record order from the seed
	led := map[string][2]float64{}
	if seedPath != "" {
		if s := LoadGcrSeed(seedPath); s != nil {
			R.Seed, R.SeedN = seedPath, len(s)
			for c, x := range s {
				led[c] = x
			}
		}
	}
	type armA struct {
		truthy  bool
		creator string
		crPct   float64
	}
	armAnn := map[FKey]armA{}
	gcr := map[FKey]bool{}
	gcrWhy := map[FKey]string{}
	for _, e := range F.ledger {
		if e.arm {
			armAnn[e.k] = armA{e.truthy, e.creator, e.crPct}
			x := led[e.creator]
			gcr[e.k] = e.creator != "" && e.crPct >= 3 && x[0] >= 2 && x[1] <= -0.05
			if gcr[e.k] {
				gcrWhy[e.k] = fmt.Sprintf("creator %s, %.1f%% of the curve, ledger %d fills %s SOL", shortW(e.creator), e.crPct, int(x[0]), fmtSigned(x[1], 3))
			}
			continue
		}
		if a, ok := armAnn[e.k]; ok && a.truthy && a.creator != "" && a.crPct >= 3 {
			x := led[a.creator]
			led[a.creator] = [2]float64{x[0] + 1, x[1] + e.pnl}
		}
	}
	for _, k := range F.realOrd {
		R.RealSum += F.real[k]
	}
	R.NReal = len(F.real)
	kindOf := func(k FKey) string { return laneKind(F.kind[k]) } // T2 / RA / SCH (dip69)
	tally := func(row *FiltRow, v float64) {
		if v > 0 {
			row.WinN++
			row.WinSol += v
		} else {
			row.LoseN++
			row.LoseSol += v
		}
	}
	// LIVE skips
	byWhy := map[string]*FiltRow{}
	for _, f := range optLiveFilters {
		byWhy[f.why] = &FiltRow{Key: f.why, Name: f.name, Type: "LIVE", Note: "paper; blocked = triggers skipped, W/L = the ones that would have filled"}
	}
	for _, f := range liveFilters {
		byWhy[f.why] = &FiltRow{Key: f.why, Name: f.name, Type: "LIVE", Note: "paper; blocked = triggers skipped, W/L = the ones that would have filled"}
	}
	mode := func(live bool) string {
		if live {
			return "mode live; "
		}
		return "mode LOG (skips nothing now); "
	}
	for _, f := range d43LiveFilters { // v5: A6 / A4 in live mode skip triggers
		byWhy[f.why] = &FiltRow{Key: f.why, Name: f.name + F.modeTag(f.key), Type: "LIVE",
			Note: "calibrated (paper -> cal); blocked = T2 triggers skipped at the arm, W/L = the ones whose shadow filled"}
	}
	for _, f := range d47LiveFilters { // v5 (dip47)
		note := "calibrated (paper -> cal); blocked = T2 triggers skipped at the arm, W/L = the ones whose shadow filled"
		if f.why == "rearm_cap" {
			note = "counted; a re-arm has no shadow window (no value)"
		}
		if f.why == "fresh_holders" {
			note = "calibrated (paper -> cal) on the T2 lane; re-arm lane skips counted (no shadow window)"
		}
		byWhy[f.why] = &FiltRow{Key: f.why, Name: f.name, Type: "LIVE", Note: note}
	}
	for _, f := range d37LiveFilters {
		note := "paper; blocked = triggers skipped, W/L = the ones that would have filled"
		switch f.why {
		case "wh_loss":
			note = mode(F.modeWh) + note
		case "rearm_wh_loss":
			note = mode(F.modeWh) + "counted; a re-arm has no shadow window (no paper outcome)"
		case "holder_loss":
			note = mode(F.modeHl) + note + " (re-arm skips counted, no paper)"
		}
		name := f.name
		switch f.why { // the ledger rows carry the control file's current mode in their name
		case "wh_loss", "rearm_wh_loss":
			name += map[bool]string{true: " [live]", false: " [log]"}[F.modeWh]
		case "holder_loss":
			name += map[bool]string{true: " [live]", false: " [log]"}[F.modeHl]
		}
		byWhy[f.why] = &FiltRow{Key: f.why, Name: name, Type: "LIVE", Note: note}
	}
	if len(F.raSh) > 0 { // dip73: the re-arm lane's skips are scored by their RA skip shadows on this run
		for _, k := range []string{"fresh_holders", "rearm_cap", "rearm_wh_loss", "holder_loss", "blocklist", "m2_unseen"} {
			if row := byWhy[k]; row != nil {
				row.Note += "; re-arm skips: the RA skip shadow's paper"
			}
		}
	}
	for _, s := range F.skips {
		row := byWhy[s.why]
		w, ok := F.shW[s.sig]
		v, vok := F.paper(w, ok)
		if s.ra { // dip73: a re-arm skip has no T2 shadow; its RA skip shadow's paper when the run wrote one (rearm_skip_shadow log)
			v, vok = F.raPaper(s)
		}
		if row != nil {
			row.Blocked++
			if vok {
				tally(row, v)
			}
			var mv *FMove
			if ok {
				mv = F.moves[w]
			}
			kd := "T2"
			if s.ra {
				kd = "RA"
			}
			R.Items = append(R.Items, FiltItem{T: s.t, Live: true, Filter: s.why, Name: row.Name, Rules: []string{s.why}, Names: []string{row.Name}, Kind: kd,
				Mint: s.mint, W: noW, Scored: vok, Sol: v, Sig: s.sig, Move: mv})
		}
	}
	// dip36 blocklist per-send (presend_live_blocklist_withheld): its windows join the LIVE blocklist row
	if len(F.blOrd) > 0 {
		if row := byWhy["blocklist"]; row != nil {
			armSkips := row.Blocked
			later, laterSol, never := 0, 0.0, 0
			for _, k := range F.blOrd {
				g := F.blWin[k]
				if F.fills[k.W] {
					later++
					laterSol += F.real[k]
					continue
				}
				never++
				row.Blocked++
				v, vok, tsig, mv := F.winPaper(k.W, g.kind)
				if vok {
					tally(row, v)
				}
				R.Items = append(R.Items, FiltItem{T: g.t, Live: true, Filter: "blocklist", Name: row.Name, Rules: []string{"blocklist"}, Names: []string{row.Name},
					Kind: g.kind, Mint: k.Mint, W: k.W, Scored: vok, Sol: v, Sig: tsig, Move: mv})
			}
			row.Note = fmt.Sprintf("paper; %d arm skips + per-send: %d sends withheld, %d windows never filled, %d filled later (real P&L %s)", armSkips, F.blHeld, never, later,
				fmtSigned(laterSol, 3))
		}
	}
	for _, f := range liveFilters {
		row := *byWhy[f.why]
		row.Name = F.liveName(row.Name, liveModeKey[f.why]) // v5: " [log]" once the control key put it in log mode
		R.Rows = append(R.Rows, row)
	}
	for _, f := range optLiveFilters {
		if byWhy[f.why].Blocked > 0 || F.d37 {
			row := *byWhy[f.why]
			row.Name = F.liveName(row.Name, liveModeKey[f.why])
			R.Rows = append(R.Rows, row)
		}
	}
	for _, f := range d43LiveFilters { // v5: the mint ledger / fan-out LIVE (r84: "mint_ledger_live": true)
		if byWhy[f.why].Blocked > 0 || F.modeSeen(f.key, "live") {
			R.Rows = append(R.Rows, *byWhy[f.why])
		}
	}
	for _, f := range d37LiveFilters {
		show := byWhy[f.why].Blocked > 0 || F.d37
		// a ledger in log mode (the control file) is a LOG row ("... (log mode)" below), not a LIVE one, unless it skipped while live
		switch f.why {
		case "wh_loss", "rearm_wh_loss":
			show = show && (F.modeWh || byWhy[f.why].Blocked > 0)
		case "holder_loss":
			show = show && (F.modeHl || byWhy[f.why].Blocked > 0)
		}
		if show {
			R.Rows = append(R.Rows, *byWhy[f.why])
		}
	}
	// dip73: FLEETSHIELD's re-arm skips scored by their RA skip shadows (only on a run that wrote shadows: an older run's table unchanged)
	if len(F.raSh) > 0 && len(F.raFleet) > 0 {
		row := FiltRow{Key: "rearm_fleet_fp", Name: "FLEETSHIELD (re-arm)", Type: "LIVE",
			Note: "RA skip shadow paper (rearm_skip_shadow log; RA's window rules, no live stops: an upper bound); blocked = re-arm skips, W/L = the windows with a fill chance"}
		for _, s := range F.raFleet {
			row.Blocked++
			v, vok := F.raPaper(s)
			if vok {
				tally(&row, v)
			}
			R.Items = append(R.Items, FiltItem{T: s.t, Live: true, Filter: s.why, Name: row.Name, Rules: []string{s.why}, Names: []string{row.Name}, Kind: "RA",
				Mint: s.mint, W: noW, Scored: vok, Sol: v})
		}
		R.Rows = append(R.Rows, row)
	}
	// dip89: BUNDLEBAIT's re-arm skips, each rule its own LIVE row once it skipped a window: scored by the RA skip shadows when the run
	// wrote them (rearm_skip_shadow log), counted otherwise (a re-arm skip has no other shadow window)
	for _, f := range []struct{ why, name string }{{"rearm_bundlebait", "BUNDLEBAIT A (re-arm)"}, {"rearm_bundlebait_b", "BUNDLEBAIT B (re-arm)"}} {
		row := FiltRow{Key: f.why, Name: f.name, Type: "LIVE", Note: "counted; re-arm windows not armed (no RA skip shadow in this run: no value)"}
		if len(F.raSh) > 0 {
			row.Note = "RA skip shadow paper (rearm_skip_shadow log; RA's window rules, no live stops: an upper bound); blocked = re-arm windows not armed, W/L = the windows with a fill chance"
		}
		for _, s := range F.raBB {
			if s.why != f.why {
				continue
			}
			row.Blocked++
			v, vok := F.raPaper(s)
			if vok {
				tally(&row, v)
			}
			R.Items = append(R.Items, FiltItem{T: s.t, Live: true, Filter: s.why, Name: row.Name, Rules: []string{s.why}, Names: []string{row.Name}, Kind: "RA",
				Mint: s.mint, W: noW, Scored: vok, Sol: v})
		}
		if row.Blocked > 0 {
			R.Rows = append(R.Rows, row)
		}
	}
	// v5 (dip47): GRPSIGN's T2 skip, the re-arm cap, the pause window, the re-arm fleet rule live (each once it acted, or on a dip47 run)
	for _, f := range d47LiveFilters {
		if byWhy[f.why].Blocked > 0 {
			row := *byWhy[f.why]
			row.Name = F.liveName(row.Name, liveModeKey[f.why])
			R.Rows = append(R.Rows, row)
		}
	}
	if F.pauseAny {
		n := max(F.pauseSkips, F.pauseEnd)
		R.Rows = append(R.Rows, FiltRow{Key: "pause_window", Name: "pause window", Type: "LIVE", Blocked: int(n),
			Note: fmt.Sprintf("counted; arms skipped inside the pause (no record per trigger: no value); %d in ended pauses", F.pauseSkips)})
	}
	if len(F.rfWin) > 0 {
		row := FiltRow{Key: "rfleet_live", Name: "FLEETFLOW-OLD (live)", Type: "LIVE"}
		later, laterSol := 0, 0.0
		for _, g := range F.rfWin {
			if F.fills[g.k.W] {
				later++
				laterSol += F.real[g.k]
				continue
			}
			row.Blocked++
			R.Items = append(R.Items, FiltItem{T: g.t, Live: true, Filter: "rfleet_live", Name: row.Name, Rules: []string{"rfleet_live"}, Names: []string{row.Name},
				Kind: "RA", Mint: g.k.Mint, W: g.k.W, Sig: fmt.Sprintf("w%d", g.k.W)})
		}
		row.Note = fmt.Sprintf("counted; re-arm windows with withheld tries: %d never filled (no shadow: no value), %d filled later (real P&L %s)", row.Blocked, later, fmtSigned(laterSol, 3))
		R.Rows = append(R.Rows, row)
	}
	// v5 (dip49) the rival gate live: T2 windows whose tries it withheld (blocked = never filled: the shadow's paper, calibrated)
	if len(F.rgWin) > 0 {
		row := FiltRow{Key: "rgate_live", Name: F.liveName("rival gate (T2)", "rival_gate"), Type: "LIVE"}
		later, laterSol := 0, 0.0
		for _, g := range F.rgWin {
			if F.fills[g.k.W] {
				later++
				laterSol += F.real[g.k]
				continue
			}
			row.Blocked++
			v, vok, tsig, mv := F.winPaper(g.k.W, g.kind)
			if vok {
				tally(&row, v)
			}
			R.Items = append(R.Items, FiltItem{T: g.t, Live: true, Filter: "rgate_live", Name: row.Name, Rules: []string{"rgate_live"}, Names: []string{row.Name},
				Kind: g.kind, Mint: g.k.Mint, W: g.k.W, Scored: vok, Sol: v, Sig: tsig, Move: mv})
		}
		row.Note = fmt.Sprintf("calibrated (paper -> cal); T2 windows with withheld tries: %d never filled, %d filled later (real P&L %s)", row.Blocked, later, fmtSigned(laterSol, 3))
		R.Rows = append(R.Rows, row)
	}
	// dip36 LIVE no-bot gate: windows whose sends it withheld (blocked = never filled; the ones that filled later in the note)
	if len(F.fpWin) > 0 || F.fpHeld > 0 || F.d37 {
		row := FiltRow{Key: "fpnb_live", Name: "no-bot filter", Type: "LIVE"}
		later, laterSol := 0, 0.0
		for _, g := range F.fpWin {
			if g.filled {
				later++
				laterSol += F.real[g.k]
				continue
			}
			row.Blocked++
			v, vok, tsig, mv := F.winPaper(g.k.W, g.kind)
			if vok {
				tally(&row, v)
			}
			R.Items = append(R.Items, FiltItem{T: g.t, Live: true, Filter: "fpnb_live", Name: row.Name, Rules: []string{"fpnb_live"}, Names: []string{row.Name},
				Kind: g.kind, Mint: g.k.Mint, W: g.k.W, Scored: vok, Sol: v, Sig: tsig, Move: mv})
		}
		row.Note = fmt.Sprintf("paper; %d sends withheld; %d windows never filled, %d filled later (real P&L %s)", F.fpHeld, row.Blocked, later, fmtSigned(laterSol, 3))
		if F.d37 { // dip37: the stale hold's share of the withheld sends
			row.Note += fmt.Sprintf("; stale-hold withheld %d", F.fpStale)
		}
		R.Rows = append(R.Rows, row)
	}
	// dip37b LIVE SKIP-2 gate: windows whose sends it withheld (blocked = never filled, with the shadow's paper where a T2 window has one; the
	// ones that filled later in the note with their real P&L)
	if F.s2Live || len(F.s2Win) > 0 {
		row := FiltRow{Key: "skip2_live", Name: "skip2 per-send", Type: "LIVE"}
		later, laterSol := 0, 0.0
		for _, g := range F.s2Win {
			if g.filled {
				later++
				laterSol += F.real[g.k]
				continue
			}
			row.Blocked++
			sig, has := F.liveSig[g.k.W]
			sw, inSh := F.shW[sig]
			v, vok := F.paper(sw, has && inSh && g.kind == "T2")
			if vok {
				tally(&row, v)
			}
			tsig := sig
			if !has {
				tsig = fmt.Sprintf("w%d", g.k.W)
			}
			R.Items = append(R.Items, FiltItem{T: g.t, Live: true, Filter: "skip2_live", Name: row.Name, Rules: []string{"skip2_live"}, Names: []string{row.Name},
				Kind: g.kind, Mint: g.k.Mint, W: g.k.W, Scored: vok, Sol: v, Sig: tsig})
		}
		row.Note = fmt.Sprintf("%d sends withheld (stale-hold %d); %d windows never filled (paper where the shadow has one), %d filled later (real P&L %s)",
			F.s2Held, F.s2Stale, row.Blocked, later, fmtSigned(laterSol, 3))
		R.Rows = append(R.Rows, row)
	}
	// dip39 LIVE bot depth gate: windows whose sends it withheld (blocked = never filled, with the shadow's paper where a T2 window
	// has one; the ones that filled later in the note with their real P&L)
	if len(F.bdOrd) > 0 {
		row := FiltRow{Key: "botdepth_live", Name: "bot depth (live)", Type: "LIVE"}
		later, laterSol := 0, 0.0
		for _, k := range F.bdOrd {
			g := F.bdWin[k]
			if F.fills[k.W] {
				later++
				laterSol += F.real[k]
				continue
			}
			row.Blocked++
			v, vok, tsig, mv := F.winPaper(k.W, g.kind)
			if vok {
				tally(&row, v)
			}
			R.Items = append(R.Items, FiltItem{T: g.t, Live: true, Filter: "botdepth_live", Name: row.Name, Rules: []string{"botdepth_live"}, Names: []string{row.Name},
				Kind: g.kind, Mint: k.Mint, W: k.W, Scored: vok, Sol: v, Sig: tsig, Move: mv})
		}
		row.Note = fmt.Sprintf("paper; %d sends withheld; %d windows never filled, %d filled later (real P&L %s)", F.bdHeld, row.Blocked, later, fmtSigned(laterSol, 3))
		R.Rows = append(R.Rows, row)
	}
	// LIVE deeper limit
	if len(F.deepW) > 0 {
		R.Deep = true
		R.DeepWindows = len(F.deepW)
		row := FiltRow{Key: "deeper", Name: "DEEPLIMIT", Type: "LIVE"}
		for _, w := range F.deepOrd {
			if F.fills[w] {
				continue
			}
			row.Blocked++
			sig, has := F.liveSig[w]
			sw, inSh := F.shW[sig]
			var v float64
			var vok bool
			var mv *FMove
			if has && inSh {
				v, vok = F.paper(sw, true)
				if vok {
					tally(&row, v)
				}
				mv = F.moves[sw]
			}
			a := F.liveArm[w]
			tsig := sig
			if !has {
				tsig = "w" + strconv.FormatInt(w, 10)
			}
			R.Items = append(R.Items, FiltItem{T: a.t, Live: true, Filter: "deeper", Name: row.Name, Rules: []string{"deeper"}, Names: []string{row.Name}, Kind: "T2",
				Mint: a.mint, W: w, Scored: vok, Sol: v, Sig: tsig, Move: mv})
		}
		var dreal float64
		for _, k := range F.fillOrd {
			f := F.fillAnn[k]
			if !f.deep {
				continue
			}
			R.DeepFills++
			dreal += F.real[k]
			r, rok := F.real[k]
			if !rok {
				continue
			}
			if kindOf(k) != "T2" { // a re-arm window has no shadow: its deep fills are shown apart, not in the gain
				R.DeepRAN++
				R.DeepRAReal += r
				continue
			}
			R.DeepRealN++
			R.DeepReal += r
			sig, has := F.liveSig[k.W]
			sw, inSh := F.shW[sig]
			p, pok := F.paper(sw, has && inSh)
			if pok {
				R.DeepPaperN++
				R.DeepPaper += p
				R.deepPapers = append(R.deepPapers, p)
			}
			R.DeepGain += r - p
		}
		row.Note = fmt.Sprintf("paper estimate, T2; %d windows ran deep, %d still filled deeper (real P&L %s)", len(F.deepW), R.DeepFills, fmtSigned(dreal, 3))
		R.DeepNet = row.Net() + R.DeepGain
		R.Rows = append(R.Rows, row)
	}
	// v4 (dip38+ dipmon): every LIVE row that blocked says how much of it the paper could score
	for i := range R.Rows {
		row := &R.Rows[i]
		if row.Type != "LIVE" || row.Blocked == 0 {
			continue
		}
		sc, ra, sch, nf := 0, 0, 0, 0
		for _, it := range R.Items {
			if !it.Live || it.Filter != row.Key {
				continue
			}
			switch {
			case it.Scored:
				sc++
			case it.Kind == "RA":
				ra++
			case it.Kind == "SCH":
				sch++
			default:
				nf++
			}
		}
		row.Note += fmt.Sprintf("; paper-scored %d/%d (no value: %d re-arm = no shadow, %d T2 shadow never filled", sc, row.Blocked, ra, nf)
		if sch > 0 { // dip69: an SCH window has no shadow either
			row.Note += fmt.Sprintf(", %d SCH = no shadow", sch)
		}
		row.Note += ")"
	}
	// LOG rules on the real fills: one row per rule; one list item per fill with every rule that caught it
	logItem := map[FKey]int{}
	var logItems []FiltItem
	preWhy := func(key string, k FKey) string {
		if key == "gcr" {
			return gcrWhy[k]
		}
		if x := F.log35[k]; x != nil {
			switch key {
			case "crlog":
				return x.crWhy
			case "bl_rearm":
				return x.blRaWhy
			case "cx2":
				return x.cx2Why
			case "eqgrp":
				return x.eqWhy
			case "fam":
				return x.famWhy
			case "fpnb":
				return x.fpnbWhy
			case "skip2":
				return x.skip2Why
			case "botdepth":
				return x.bdWhy
			}
		}
		if r := LogRuleOf(key); r != nil {
			_, why := r.Flag(F.rs, F.fillObj[k])
			return why
		}
		x := F.armF3[k]
		if x == nil {
			return ""
		}
		if key == "q3a" {
			return fmt.Sprintf("token trades in 120 s %.0f, whale's dumps %.0f", fz(x.N120), fz(x.WhDumps))
		}
		return fmt.Sprintf("fresh holders %.1f%% (%.0f wallets)", fz(x.Fresh), fz(x.FreshN))
	}
	logrule := func(key, name string, keys []FKey, note string) {
		row := FiltRow{Key: key, Name: name, Type: "LOG", Note: note}
		for _, k := range keys {
			v, ok := F.real[k]
			if !ok {
				continue
			}
			row.Blocked++
			tally(&row, v)
			short := LogRuleName(key)
			if i, ok := logItem[k]; ok {
				it := &logItems[i]
				it.Rules = append(it.Rules, key)
				it.Names = append(it.Names, short)
				it.Why = append(it.Why, logWhy(key, F.fillAnn[k], preWhy(key, k)))
				it.Name = strings.Join(it.Names, ", ")
			} else {
				t := int64(0)
				if f := F.fillAnn[k]; f != nil {
					t = f.t
				}
				logItem[k] = len(logItems)
				logItems = append(logItems, FiltItem{T: t, Filter: key, Name: short, Rules: []string{key}, Names: []string{short}, Kind: kindOf(k),
					Mint: k.Mint, W: k.W, Scored: true, Sol: v, Why: []string{logWhy(key, F.fillAnn[k], preWhy(key, k))}})
			}
			if key == "guard" {
				if f := F.fillAnn[k]; f != nil {
					if g := f.ann.guard(); g != nil {
						logItems[logItem[k]].GuardPct = fz(g.Pct)
					}
				}
			}
		}
		R.Rows = append(R.Rows, row)
	}
	var ks []FKey
	for _, k := range F.realOrd {
		if gcr[k] {
			ks = append(ks, k)
		}
	}
	gcrName, gcrNote := "bad creator", "real fills"
	if R.Seed == "" {
		gcrName, gcrNote = "bad creator (run only)", "real fills; no ledger seed: this run's own fills only"
	}
	logrule("gcr", gcrName, ks, gcrNote)
	pick := func(f func(a *fAnn) bool) []FKey {
		var out []FKey
		for _, k := range F.fillOrd {
			if f(F.fillAnn[k].ann) {
				out = append(out, k)
			}
		}
		return out
	}
	logrule("st", "SELLTIMER", pick(func(a *fAnn) bool { return fTruthy(a.StBlock) }), "real fills (needs the safe on-chain check to be real)")
	if len(F.deepW) == 0 {
		logrule("ctx85", "CTX85 (DEEPLIMIT, log)", pick(func(a *fAnn) bool { return fTruthy(a.Ctx85) }), "real fills")
	}
	logrule("grp", "GROUPRISK (new)", pick((*fAnn).GroupRisk), "real fills; risky holders of any size summed >= 6%")
	logrule("hc", "holder clock (approx)", pick((*fAnn).HolderClock), "real fills")
	// dip32 (--presend-live-f3-log): QUIET3-A and the fresh holders, from the arm's "f3", on the real fills
	if len(F.armF3) > 0 {
		pickF3 := func(f func(x *fF3) bool) []FKey {
			var out []FKey
			for _, k := range F.realOrd {
				if x := F.armF3[k]; x != nil && f(x) {
					out = append(out, k)
				}
			}
			return out
		}
		logrule("q3a", "QUIET3-A (log)", pickF3(func(x *fF3) bool { return x.Q3a }), "real fills; T2 quiet token + whale with <= 3 dumps")
		if F.q3Live { // QUIET3-A ran live (11-03): the log row can then never fire; dropped unless it marked a fill anyway
			if r := R.Rows[len(R.Rows)-1]; r.Key == "q3a" && r.Blocked == 0 {
				R.Rows = R.Rows[:len(R.Rows)-1]
			}
		}
		logrule("fresh", "fresh holders >= 35% (log)", pickF3(func(x *fF3) bool { return fz(x.Fresh) >= 35 }), "real fills; attack guard (TAIL G3)")
	}
	// dip34/35 (log-only): the creator ledger with --presend-live-cr-log on, the equal-size group, the bundle family (fam)
	pick35 := func(f func(x *fLog35) bool) []FKey {
		var out []FKey
		for _, k := range F.realOrd {
			if x := F.log35[k]; x != nil && f(x) {
				out = append(out, k)
			}
		}
		return out
	}
	if F.anyCrLog {
		logrule("crlog", "creator loss (log)", pick35(func(x *fLog35) bool { return x.cr }), "real fills; creator ledger verdict, nothing skipped")
		if r := R.Rows[len(R.Rows)-1]; r.Key == "crlog" && r.Blocked == 0 && F.crLiveSkips() > 0 {
			R.Rows = R.Rows[:len(R.Rows)-1] // the ledger ran live: its log row is empty by design
		}
	}
	if F.anyEq {
		logrule("eqgrp", "equal-size group (log)", pick35(func(x *fLog35) bool { return x.eq }), "real fills; >= 3 holders with the same bag")
	}
	if F.anyFam {
		logrule("fam", "bundle family fam (log)", pick35(func(x *fLog35) bool { return x.fam }), "real fills; launch-slot + transfer-fed holders >= 26.8%")
	}
	// dip36 (log-only): FP-NOBOT at the send that decided the fill (covered, warm, score >= thr)
	if F.anyFpnb || F.d37 {
		logrule("fpnb", "no-bot filter (log)", pick35(func(x *fLog35) bool { return x.fpnb }), "real fills; FP-NOBOT no-follower score >= thr at the deciding send")
	}
	// dip36 (log-only): SKIP-2 per-send at the send that decided the fill (covered, score < thr)
	if (F.anySkip2 || F.d37) && !F.s2Live { // dip37b: a LIVE row instead while its gate is live
		logrule("skip2", "skip2 per-send (log)", pick35(func(x *fLog35) bool { return x.skip2 }), "real fills; SKIP-2 logistic score < thr at the deciding send")
	}
	// dip37 the whale ledger's other rule (mean when sum is live and back) and the ledgers' log-mode would-skips, on the real fills
	if F.whOn {
		other := "mean"
		if F.whMean {
			other = "sum"
		}
		logrule("wh_other", "whale ledger "+other+" rule (log)", pick35(func(x *fLog35) bool { return x.whOther }), "real fills; the whale ledger's other rule ("+other+") would have skipped")
		// the ledger as a LOG row while the control file has it in log mode (or when it would-skipped fills earlier in log mode)
		if ks := pick35(func(x *fLog35) bool { return x.whWould }); !F.modeWh || len(ks) > 0 {
			logrule("wh_logmode", "whale loss (log mode)", ks, "real fills armed while the whale ledger ran in log mode")
		}
	}
	if F.hlOn {
		if ks := pick35(func(x *fLog35) bool { return x.hlWould }); !F.modeHl || len(ks) > 0 {
			logrule("hl_logmode", "holder loss (log mode)", ks, "real fills armed while the holder ledger ran in log mode")
		}
	}
	// dip37 HYBRID-2 (log only): the arm rule nd >= 1 AND (re-arm OR T2 age >= 30) would not have kept it
	if F.anyH2 || F.d37 {
		logrule("h2", "HYBRID-2 gate (log)", pick35(func(x *fLog35) bool { return x.h2 }), "real fills; h2_keep false: no M2-scored dump before the trigger, or T2 age < 30")
	}
	// dip78 "blocklist_rearm": "log": the re-arm fills a blocklist hit would have skipped at their check
	if F.anyBlRa {
		logrule("bl_rearm", "RA blocklist (log)", pick35(func(x *fLog35) bool { return x.blRa }), "real fills; re-arm windows armed while \"blocklist_rearm\" was log: a listed dumper / holder / launcher would have skipped the check")
	}
	// dip79 CROWDEXIT2: the real fills the wide holder set would have aborted (flagged = would_abort at our buy's position)
	if F.anyCx2 {
		logrule("cx2", "CROWDEXIT2 (log)", pick35(func(x *fLog35) bool { return x.cx2 }), "real fills; the wide holder set (\"crowdexit2\" keys): its threshold of holders below 90% of their signing bag at our landing")
	}
	// dip39 bot depth in log mode (the control file): the fills whose filling attempt it would have withheld
	if F.anyBdLg {
		logrule("botdepth", "bot depth (log)", pick35(func(x *fLog35) bool { return x.bd }), "real fills; too few bots trading the token at the filling attempt (would have withheld it)")
	}
	// v4: the LOG rule registry (dip43+ verdicts on the fill records; logrules.go), each once a fill carries its field
	if !NoV4 {
		for i := range LogRules {
			r := &LogRules[i]
			present := false
			var ks []FKey
			for _, k := range F.fillOrd {
				fo := F.fillObj[k]
				if fo == nil {
					continue
				}
				if r.Present(F.rs, fo) {
					present = true
				}
				if ok, _ := r.Flag(F.rs, fo); ok {
					ks = append(ks, k)
				}
			}
			if r.ModeKey != "" && F.modeSeen(r.ModeKey, "live") && !F.modeSeen(r.ModeKey, "log") && len(ks) == 0 {
				present = false // v5: it ran live the whole run and flagged no fill: its LIVE row says what it did
			}
			if present {
				logrule(r.Key, F.logName(r.Name, r.ModeKey), ks, F.logNote(r.Note, r.ModeKey))
			}
		}
	}
	// dip30 LANDING GUARD (log only): the wallets chosen at signing still hold >= the guard's % at our landing
	if F.anyGuard {
		logrule("guard", "LANDGUARD (new)", pick((*fAnn).LandingGuard), "real fills; the signing-time set still holding at landing")
	} else {
		R.Rows = append(R.Rows, FiltRow{Key: "guard", Name: "LANDGUARD (new)", Type: "LOG", NA: true, Note: "n/a (dip30+)"})
	}
	R.Items = append(R.Items, logItems...)
	for _, r := range R.Rows {
		t := &R.Log
		if r.Type == "LIVE" {
			t = &R.Live
		}
		t.Blocked += r.Blocked
		t.WinN += r.WinN
		t.LoseN += r.LoseN
		t.WinSol += r.WinSol
		t.LoseSol += r.LoseSol
		t.Net += r.Net()
	}
	R.uniqueTotals(logItems)
	R.HasGuard = F.anyGuard
	R.Q3Live = F.q3Live
	R.Any = len(F.skips) > 0 || len(F.deepW) > 0 || F.anyAnn
	sort.SliceStable(R.Items, func(i, j int) bool { return R.Items[i].T > R.Items[j].T })
	R.byFill = map[FKey]int{}
	for i, it := range R.Items {
		if !it.Live {
			R.byFill[FKey{it.W, it.Mint}] = i
		}
	}
	return R
}

// NFlagged: the real positions at least one LOG rule would have blocked.
func (R *FiltReport) NFlagged() int {
	if R == nil {
		return 0
	}
	return len(R.byFill)
}

// Flag: the LOG item of a real position (w, mint) = every rule that would have blocked it; false = no rule would have.
// The one source of truth for the Trades dot, the info key and the Filters list.
func (R *FiltReport) Flag(w int64, mint string) (FiltItem, bool) {
	if R == nil {
		return FiltItem{}, false
	}
	i, ok := R.byFill[FKey{w, mint}]
	if !ok {
		return FiltItem{}, false
	}
	return R.Items[i], true
}

// uniqueTotals: LIVE = each trigger once (the rows count a trigger once per row: the same sig skipped under two reasons,
// or skipped and also a refused deeper window, would be twice; on r40 / r42 the five LIVE rows turn out disjoint, so
// LiveDup is 0 there, but the dedupe by sig is what guarantees it), LOG = each real fill once, ALL = both. The two
// sets are disjoint (a skipped trigger never became a fill), so ALL is their plain sum.
func (R *FiltReport) uniqueTotals(logItems []FiltItem) {
	type tv struct {
		v  float64
		ok bool
	}
	seen := map[string]*tv{}
	var order []string
	rowN := 0
	for _, it := range R.Items {
		if !it.Live {
			continue
		}
		rowN++
		key := it.Sig
		if key == "" {
			key = "item:" + it.Filter + ":" + it.Mint + ":" + strconv.FormatInt(it.T, 10)
		}
		if x, ok := seen[key]; ok {
			if !x.ok && it.Scored {
				x.v, x.ok = it.Sol, true
			}
			continue
		}
		seen[key] = &tv{it.Sol, it.Scored}
		order = append(order, key)
	}
	add := func(t *FiltTotal, v float64) {
		if v > 0 {
			t.WinN++
			t.WinSol += v
		} else {
			t.LoseN++
			t.LoseSol += v
		}
	}
	for _, k := range order {
		R.LiveU.Blocked++
		if x := seen[k]; x.ok {
			add(&R.LiveU, x.v)
		}
	}
	R.LiveU.Net = -(R.LiveU.WinSol + R.LiveU.LoseSol)
	R.LiveDup = R.Live.Blocked - R.LiveU.Blocked
	for _, it := range logItems {
		R.LogU.Blocked++
		add(&R.LogU, it.Sol)
		if len(it.Rules) > 1 {
			R.LogMulti++
		}
	}
	R.LogU.Net = -(R.LogU.WinSol + R.LogU.LoseSol)
	R.LogDup = R.Log.Blocked - R.LogU.Blocked
	R.All = FiltTotal{Blocked: R.LiveU.Blocked + R.LogU.Blocked, WinN: R.LiveU.WinN + R.LogU.WinN, LoseN: R.LiveU.LoseN + R.LogU.LoseN,
		WinSol: R.LiveU.WinSol + R.LogU.WinSol, LoseSol: R.LiveU.LoseSol + R.LogU.LoseSol}
	R.All.Net = -(R.All.WinSol + R.All.LoseSol)
}

func shortW(w string) string {
	if len(w) > 8 {
		return w[:8]
	}
	return w
}

// risky: a holder like the safe sell timer's risky one (>= 5 holds at risk, hz3 >= 0.3).
func (h fHolder) risky() bool { return fz(h.Risk) >= 5 && fz(h.Hz3) >= 0.3 }

// logWhy: one LOG rule's reason numbers for a fill (from its annotation; gcr's is the ledger line captured at arm time).
func logWhy(key string, f *fFill, gcrWhy string) string {
	if key == "gcr" {
		return gcrWhy
	}
	if key == "q3a" || key == "fresh" || key == "fpnb" || key == "skip2" || key == "botdepth" || key == "bl_rearm" || LogRuleOf(key) != nil { // dip32: preformatted from the arm's "f3" (passed in gcrWhy's place); dip36 fpnb
		return gcrWhy
	}
	if f == nil || f.ann == nil {
		return ""
	}
	a := f.ann
	hold := func(h fHolder) string { return fmt.Sprintf("%s %.1f%%", shortW(h.W), fz(h.Pct)) }
	switch key {
	case "st": // the biggest risky holder, else the one with the highest hz3
		var best *fHolder
		for i := range a.Holders {
			h := &a.Holders[i]
			if h.risky() && (best == nil || fz(h.Pct) > fz(best.Pct)) {
				best = h
			}
		}
		if best == nil {
			for i := range a.Holders {
				h := &a.Holders[i]
				if best == nil || fz(h.Hz3) > fz(best.Hz3) {
					best = h
				}
			}
		}
		if best == nil {
			return "engine flag, no holder logged"
		}
		return fmt.Sprintf("holder %s, hz3 %.2f", hold(*best), fz(best.Hz3))
	case "hc":
		var best *fHolder
		for i := range a.Holders {
			h := &a.Holders[i]
			if fz(h.Pct) >= 6 && fz(h.N) >= 5 && fz(h.H3) >= 0.3 && (best == nil || fz(h.Pct) > fz(best.Pct)) {
				best = h
			}
		}
		if best == nil {
			return ""
		}
		return fmt.Sprintf("holder %s, h3 %.2f", hold(*best), fz(best.H3))
	case "grp":
		var parts []string
		sum := 0.0
		for _, h := range a.Holders {
			if h.risky() {
				parts = append(parts, hold(h))
				sum += fz(h.Pct)
			}
		}
		if a.GrpPct != nil && *a.GrpPct > 0 {
			sum = *a.GrpPct
		}
		switch len(parts) {
		case 0:
			return fmt.Sprintf("%.1f%% risky holders", sum)
		case 1:
			return fmt.Sprintf("%.1f%% = %s", sum, parts[0])
		}
		return fmt.Sprintf("%.1f%% = %s", sum, strings.Join(parts, " + "))
	case "guard":
		g := a.guard()
		if g == nil {
			return ""
		}
		s := fmt.Sprintf("guard set %.1f%% at landing", fz(g.Pct))
		if len(g.Set) > 1 {
			var ps []string
			for _, x := range g.Set {
				ps = append(ps, fmt.Sprintf("%s %.1f%%", shortW(x.W), fz(x.LandPct)))
			}
			s += " = " + strings.Join(ps, " + ")
		}
		return s
	case "ctx85":
		return "CTX85 flag"
	}
	return ""
}

// fmtSigned is Python's format(x, '+.Nf').
func fmtSigned(x float64, prec int) string {
	s := strconv.FormatFloat(x, 'f', prec, 64)
	if !strings.HasPrefix(s, "-") {
		s = "+" + s
	}
	return s
}

// FiltTableLines: the table in filters_report.py's format (header + one line per row), for the text snapshot and the
// parity test.
func (R *FiltReport) TableLines() []string {
	out := []string{fmt.Sprintf("%-26s %-4s %7s | %16s | %16s | %9s", "filter", "type", "blocked", "would win", "would lose", "net saved")}
	for _, r := range R.Rows {
		if r.NA {
			out = append(out, fmt.Sprintf("%-26s %-4s %7s   (%s: not logged by this run)", r.Name, r.Type, "n/a", strings.TrimSuffix(strings.TrimPrefix(r.Note, "n/a ("), ")")))
			continue
		}
		out = append(out, fmt.Sprintf("%-26s %-4s %7d | %4d %10s | %4d %10s | %9s   (%s)", r.Name, r.Type, r.Blocked, r.WinN, padL(fmtSigned(r.WinSol, 3), 10),
			r.LoseN, padL(fmtSigned(r.LoseSol, 3), 10), padL(fmtSigned(r.Net(), 3), 9), r.Note))
	}
	return out
}

func padL(s string, n int) string {
	if len(s) >= n {
		return s
	}
	return strings.Repeat(" ", n-len(s)) + s
}

// filtersText: the text snapshot's section (dip24+ runs with something to show).
func filtersText(v *View, ctx *Ctx) []string {
	R := v.Filt
	if R == nil || !R.Any || !filtersShown(v) {
		return nil
	}
	name := filepath.Base(ctx.Src.JSONL)
	seed := "bad creator: no ledger seed, this run's fills only"
	if R.Seed != "" {
		seed = "bad creator ledger seed " + R.Seed + " (" + strconv.Itoa(R.SeedN) + " creators)"
	}
	out := []string{"filters   " + name + ": " + strconv.Itoa(R.NReal) + " positions realized " + fmtSigned(R.RealSum, 3) + " SOL; LIVE = changed what the engine did (paper estimate), LOG = log only, would-have (real fills); " + seed}
	for _, l := range R.TableLines() {
		out = append(out, "          "+l)
	}
	if R.Deep {
		out = append(out, "          DEEPLIMIT: "+strconv.Itoa(R.DeepFills)+" deep fills, "+strconv.Itoa(R.DeepRealN)+" T2 realized "+fmtSigned(R.DeepReal, 3)+
			" vs shadow paper "+fmtSigned(R.DeepPaper, 3)+" ("+strconv.Itoa(R.DeepPaperN)+" filled at 0.88x) = gain "+fmtSigned(R.DeepGain, 3)+
			"; NET = blocks "+fmtSigned(func() float64 { r, _ := R.Row("deeper"); return r.Net() }(), 3)+" + gain = "+fmtSigned(R.DeepNet, 3)+" SOL")
		if R.DeepRAN > 0 {
			out = append(out, "          (+ "+strconv.Itoa(R.DeepRAN)+" re-arm deep fills, real "+fmtSigned(R.DeepRAReal, 3)+": no shadow, not in the gain)")
		}
	}
	tl := func(t FiltTotal) string {
		return strconv.Itoa(t.Blocked) + " blocked, would win " + strconv.Itoa(t.WinN) + " " + fmtSigned(t.WinSol, 3) + ", would lose " + strconv.Itoa(t.LoseN) + " " +
			fmtSigned(t.LoseSol, 3) + ", net saved " + fmtSigned(t.Net, 3)
	}
	if R.Calib != nil { // v4 (11-11): the LIVE paper-scored rows calibrated (calib.go)
		out = append(out, "          CALIBRATED (gatecheck 11-11): paper is ~2x optimistic; decide on cal. LIVE rows' windows -> expected live P&L:")
		for _, r := range R.Rows {
			if !r.Cal {
				continue
			}
			out = append(out, fmt.Sprintf("            %-26s cal W %4d %10s | L %4d %10s | net saved %9s (cal)   paper %s", r.Name, r.CalWinN, fmtSigned(r.CalWinSol, 3),
				r.CalLoseN, fmtSigned(r.CalLoseSol, 3), fmtSigned(r.CalNet(), 3), fmtSigned(r.Net(), 3)))
		}
	}
	out = append(out, "          LIVE total (unique triggers): "+tl(R.LiveU)+dupNote(R.LiveDup, "a trigger under 2+ LIVE rows"))
	if R.Calib != nil {
		out = append(out, "          LIVE total calibrated:        "+tl(R.LiveUCal)+" (cal)")
	}
	out = append(out, "          LOG total (unique fills):     "+tl(R.LogU)+dupNote(R.LogDup, "a fill flagged by 2+ rules; "+strconv.Itoa(R.LogMulti)+" fills"))
	out = append(out, "          ALL total:                    "+tl(R.All)+" (LIVE is paper, LOG is real fills; the sets are disjoint; estimate)")
	if R.Calib != nil {
		out = append(out, "          ALL total calibrated:         "+tl(R.AllCal)+" (LIVE cal + LOG real)")
	}
	if R.RearmSkips > 0 {
		out = append(out, "          re-arm skips: "+IC(R.RearmSkips)+" (no shadow window: not scored)")
	}
	for _, l := range v.Added {
		out = append(out, "          "+l)
	}
	// the latest LOG blocks: a real fill and every log rule that would have blocked it
	n := 0
	for _, it := range R.Items {
		if it.Live || n >= 5 {
			continue
		}
		if n == 0 {
			out = append(out, "          latest LOG blocks (would have been blocked by):")
		}
		n++
		res := "LOSE"
		if it.Sol > 0 {
			res = "WIN "
		}
		out = append(out, "            "+T12(float64(it.T), true)+"  "+it.Kind+"  "+it.Mint+"  "+res+" "+fmtSigned(it.Sol, 4)+"  "+it.Name)
	}
	return out
}

func dupNote(n int, what string) string {
	if n <= 0 {
		return " (rows do not overlap)"
	}
	return " (rows sum " + strconv.Itoa(n) + " more: " + what + ")"
}

// filtersShown: the snapshot's filters section is for dip24+ runs (older runs keep the Python dipmon v1's output).
func filtersShown(v *View) bool {
	return v.RA.On || v.AB.On || (v.D24 != nil && v.D24.Any()) || (v.Filt != nil && (v.Filt.Deep || v.Model.Filt.anyAnn))
}

// filtersJSON: the JSON snapshot's "filters" (SOL floats).
func filtersJSON(v *View, d *JObj) {
	R := v.Filt
	if R == nil || !R.Any || !filtersShown(v) {
		return
	}
	o := &JObj{}
	o.Set("seed", optStr(R.Seed))
	o.Set("seed_creators", int64(R.SeedN))
	o.Set("positions", int64(R.NReal))
	o.Set("realized_sol", PyFloat(R.RealSum))
	rows := make([]any, 0, len(R.Rows))
	for _, r := range R.Rows {
		x := &JObj{}
		x.Set("key", r.Key)
		x.Set("name", r.Name)
		x.Set("type", r.Type)
		if r.NA { // not logged by this run: no numbers
			for _, k := range []string{"blocked", "win_n", "win_sol", "lose_n", "lose_sol", "net_saved_sol"} {
				x.Set(k, nil)
			}
		} else {
			x.Set("blocked", int64(r.Blocked))
			x.Set("win_n", int64(r.WinN))
			x.Set("win_sol", PyFloat(r.WinSol))
			x.Set("lose_n", int64(r.LoseN))
			x.Set("lose_sol", PyFloat(r.LoseSol))
			x.Set("net_saved_sol", PyFloat(r.Net()))
		}
		x.Set("note", r.Note)
		x.Set("na", r.NA)
		if R.Calib != nil && r.Cal { // v4 (11-11): the calibrated LIVE row
			x.Set("cal_win_n", int64(r.CalWinN))
			x.Set("cal_win_sol", PyFloat(r.CalWinSol))
			x.Set("cal_lose_n", int64(r.CalLoseN))
			x.Set("cal_lose_sol", PyFloat(r.CalLoseSol))
			x.Set("cal_net_saved_sol", PyFloat(r.CalNet()))
		}
		rows = append(rows, x)
	}
	o.Set("rows", rows)
	if R.Deep {
		dp := &JObj{}
		dp.Set("windows", int64(R.DeepWindows))
		dp.Set("fills", int64(R.DeepFills))
		dp.Set("t2_realized", int64(R.DeepRealN))
		dp.Set("real_sol", PyFloat(R.DeepReal))
		dp.Set("shadow_filled", int64(R.DeepPaperN))
		dp.Set("shadow_paper_sol", PyFloat(R.DeepPaper))
		dp.Set("gain_sol", PyFloat(R.DeepGain))
		dp.Set("rearm_realized", int64(R.DeepRAN))
		dp.Set("rearm_real_sol", PyFloat(R.DeepRAReal))
		dp.Set("net_sol", PyFloat(R.DeepNet))
		o.Set("deep", dp)
	} else {
		o.Set("deep", nil)
	}
	tot := func(t FiltTotal) *JObj {
		x := &JObj{}
		x.Set("blocked", int64(t.Blocked))
		x.Set("win_n", int64(t.WinN))
		x.Set("win_sol", PyFloat(t.WinSol))
		x.Set("lose_n", int64(t.LoseN))
		x.Set("lose_sol", PyFloat(t.LoseSol))
		x.Set("net_saved_sol", PyFloat(t.Net))
		return x
	}
	items := []any{}
	for _, it := range R.Items {
		if !it.Scored {
			continue // the unscored (no shadow fill) ones: counted in the rows' "blocked"
		}
		x := &JObj{}
		x.Set("t", PyFloat(float64(it.T)/1e9))
		x.Set("type", map[bool]string{true: "LIVE", false: "LOG"}[it.Live])
		rs := make([]any, len(it.Rules))
		for i, r := range it.Rules {
			rs[i] = r
		}
		x.Set("rules", rs)
		x.Set("name", it.Name)
		x.Set("kind", it.Kind)
		x.Set("mint", it.Mint)
		if it.W != noW {
			x.Set("w", it.W)
		} else {
			x.Set("w", nil)
		}
		x.Set("sol", PyFloat(it.Sol))
		if R.Calib != nil && it.Cal {
			x.Set("cal_sol", PyFloat(it.CalSol))
		}
		items = append(items, x)
	}
	o.Set("items", items)
	o.Set("guard_logged", R.HasGuard)
	o.Set("live_total", tot(R.LiveU)) // unique triggers
	o.Set("log_total", tot(R.LogU))   // unique fills
	o.Set("all_total", tot(R.All))
	o.Set("live_total_rowsum", tot(R.Live))
	o.Set("log_total_rowsum", tot(R.Log))
	o.Set("live_dup", int64(R.LiveDup))
	o.Set("log_dup", int64(R.LogDup))
	o.Set("rearm_skips", R.RearmSkips)
	if R.Calib != nil {
		c := &JObj{}
		c.Set("source", R.Calib.Source)
		c.Set("made", R.Calib.Made)
		c.Set("path", optStr(R.Calib.Path))
		o.Set("calib", c)
		o.Set("live_total_cal", tot(R.LiveUCal))
		o.Set("all_total_cal", tot(R.AllCal))
	}
	d.Set("filters", o)
}

// d43Modes: the A4 fan-out / A6 mint ledger / A10 FP strict modes from a dip43 config (run_start presend_live.dip43,
// presend_live_dip43 cfg): {"mint_ledger": 0.1, "mint_ledger_live": true, "fanout": 10, "fanout_live": false, "fpnb_strict": 0.3}.
func (F *FiltAcc) d43Modes(c map[string]any) {
	for _, k := range []string{"mint_ledger", "fanout", "fpnb_strict"} {
		if v, ok := c[k]; !ok || v == nil {
			continue
		}
		m := "log"
		if b, _ := c[k+"_live"].(bool); b {
			m = "live"
		}
		F.setMode(k, m)
	}
}
