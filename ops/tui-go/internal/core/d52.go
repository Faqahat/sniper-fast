package core

// dip52 (dipmon-go-52, 11-19): additive on top of v5.
//
//   BY KIND   the pre-send P&L per ARM KIND. The engine tags a window's records with "kind" (absent = T2, "rearm" = the
//             re-arm, "predl7" = PD7, dip52); ANY other kind string is picked up as it comes (a fourth kind needs no change
//             here): fills / wins / realized / rent back / failed tries' fees per kind, T2 = the run's pre-send minus every
//             tagged kind, so the rows always add up to the "RUN P&L" line's pre-send part.
//             A try's landing record carries no kind for anything but the re-arm (dip52 engine): its kind is its window's
//             ("w"), learned from the window's tries / fill / end records.
//   PAPER     presend_live_<kind>_start / _arm / _result (PD7's log-mode records, generic per kind): windows, armed slots,
//             dumps / hit rate, the paper gross per position row at followers x1.0 / x0.8 / x0.6 for the run's size,
//             the would-send tries and their cost, the "limit met with the holder above half" class (xcross). PAPER:
//             never part of the run P&L.
//   LANES     per send lane: sent / unseen / bad-ack / fills, the whole run and the last 15 min of the file
//             (pathhealth96.py's numbers and its ALERT rule).
//   CONTROL   the newest filter state's hot keys by mode (live / log / off; any new key shows up by itself), the predl7
//             mode, the profit lock's peak / floor, the kill switch's distance, the pause window.
//
// Nothing here changes the Python-parity figures: the "RUN P&L" line is v.Total as before.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"sort"
	"strconv"
	"strings"
)

// ------------------------------------------------------------------------------------------------- kinds

// kindNames: the arm kinds' display names; any other kind shows as its raw string upper-cased.
// (dip90: the state arms' names and their short types come from their table, d90arm.go: "bn1" = BOUNCER / BN1, "sr1" = SEER / SR1.)
var kindNames = map[string]string{"t2": "T2", "rearm": "RA", "predl7": "PD7", "mh1": "MH1", "devx": "DX1", "sch": "SCH"}

// laneKind: a record's "kind" in the older T2 / RA tables (Filters, skips, v5 fills, dip43 fills): "RA" = the re-arm, "SCH" = the dip69
// SCH arm (T2's path, never a T2 window: no shadow), "MC2" = the dip78 arm (its own lane), any other kind "T2" as before.
func laneKind(k string) string {
	switch k {
	case "rearm", "RA":
		return "RA"
	case "sch":
		return "SCH"
	case "mc2": // dip78: MC2's live fills are never T2's in these tables
		return "MC2"
	case "lc1": // dip81: nor LC1's
		return "LC1"
	case "kestrel": // dip82: nor KESTREL's
		return "KESTREL"
	}
	if t, ok := kindTags[k]; ok { // dip90: nor a state arm's (BOUNCER "BN1" / SEER "SR1": a re-arm-path window of its own kind, never T2's, never the re-arm's)
		return t
	}
	return "T2"
}

// ctlNames: the display names of control keys that are filters, not arm kinds (dipmon-go-68, the owner's new names: the dip65
// rug guard's rules A / B / C); any other key shows as its KindName.
var ctlNames = map[string]string{"rearm_fleetra": "FLEETSHIELD", "small_floor": "HOLDFLOOR", "rearm_nohist": "FRESHWHALE",
	"bundlebait": "BUNDLEBAIT A", "bundlebait_b": "BUNDLEBAIT B", "bundlebait_b_pct": "BUNDLEBAIT B holder %"} // dip89

// ctlName: a control key's display name in CONTROL STATE.
func ctlName(k string) string {
	if n, ok := ctlNames[k]; ok {
		return n
	}
	return KindName(k)
}

// KindName is an arm kind's display name ("" = T2).
func KindName(k string) string {
	if k == "" {
		k = "t2"
	}
	if n, ok := kindNames[k]; ok {
		return n
	}
	return strings.ToUpper(k)
}

// normKind: a record's "kind" as an arm kind ("" = T2: absent, "t2", "T2").
func normKind(k string) string {
	k = strings.ToLower(strings.TrimSpace(k))
	if k == "t2" {
		return ""
	}
	return k
}

// TradeKind is a trade's arm kind: "t2", "rearm", or the engine's own string (PS trades only).
func TradeKind(tr *Trade) string {
	if tr == nil || tr.Rearm {
		return "rearm"
	}
	if tr.PSKind != "" {
		return tr.PSKind
	}
	return "t2"
}

// KindTag is a trade's short type: REG, T2, RA, PD7, or the raw kind upper-cased.
func KindTag(tr *Trade) string {
	if tr == nil || tr.Kind != "PS" {
		return "REG"
	}
	k := TradeKind(tr)
	if t, ok := kindTags[k]; ok { // dip90: BN1 / SR1 (the arm's name is KindName: BOUNCER / SEER)
		return t
	}
	return KindName(k)
}

// psKindEvs: the window / position records whose top-level "kind" is the arm kind (other presend_live_* records use
// "kind" for something else: the fleet's "shadow", the stall's "lag", the parity's "shadow_only", ...).
var psKindEvs = map[string]bool{"presend_live_arm": true, "presend_live_skip": true, "presend_live_disarm": true,
	"presend_live_fill": true, "presend_live_exit": true, "presend_live_close": true, "presend_live_realized": true,
	"presend_live_rearm_defer": true}

// psKindOf: a pre-send record's arm kind when it is neither T2 nor the re-arm ("" otherwise).
func psKindOf(e string, o Obj) string {
	if !psKindEvs[e] {
		return ""
	}
	k, _ := StrKey(o, "kind")
	if k = normKind(k); k == "rearm" {
		return ""
	}
	return k
}

// KindRec: a session's figures of one arm kind other than T2 and the re-arm (lamports).
type KindRec struct {
	Kind               string
	Arms, Sent         int64
	Fills, Wins, NReal int64
	Realized, Rent     int64
	Fees, FeeN         int64
	Open               map[WKey]bool
	Skips, Ends, Res   *OCounter
}

// Net is the kind's realized + rent back - failed tries' fees.
func (r *KindRec) Net() int64 { return r.Realized + r.Rent - r.Fees }

func (S *Sess) kindRec(k string) *KindRec {
	if r := S.KD[k]; r != nil {
		return r
	}
	if S.KD == nil {
		S.KD = map[string]*KindRec{}
	}
	r := &KindRec{Kind: k, Open: map[WKey]bool{}, Skips: NewOCounter(), Ends: NewOCounter(), Res: NewOCounter()}
	S.KD[k] = r
	S.KDOrder = append(S.KDOrder, k)
	return r
}

func (S *Sess) setWinKind(w int64, k string) {
	if S.WinKind == nil {
		S.WinKind = map[int64]string{}
	}
	S.WinKind[w] = k
}

// winRec handles such a kind's own window records (arm, skip, disarm, defer): true = consumed, never a T2 count (the
// engine keeps them out of T2's counters too).
func (r *KindRec) winRec(e string, o Obj, w WKey) bool {
	switch e {
	case "presend_live_arm":
		r.Arms++
		r.Open[w] = true
		return true
	case "presend_live_skip":
		r.Skips.Add(StrOr(o, "why", "?"), 1)
		return true
	case "presend_live_disarm":
		delete(r.Open, w)
		r.Ends.Add(StrOr(o, "why", "?"), 1)
		return true
	case "presend_live_rearm_defer":
		return true
	}
	return false
}

// scanTop walks the TOP-LEVEL keys of one JSON object line: f(key, value, isString). A string value comes without its
// quotes (escapes untouched), a scalar as written; objects and arrays are skipped (no call). Malformed input: it stops.
func scanTop(line []byte, f func(key, val []byte, str bool)) {
	n := len(line)
	i := 0
	for i < n && line[i] != '{' {
		i++
	}
	i++
	for i < n {
		for i < n && (line[i] == ' ' || line[i] == ',' || line[i] == '\t' || line[i] == '\n' || line[i] == '\r') {
			i++
		}
		if i >= n || line[i] != '"' {
			return
		}
		ks := i + 1
		i = strEnd(line, ks)
		if i >= n {
			return
		}
		key := line[ks:i]
		i++
		for i < n && (line[i] == ' ' || line[i] == ':' || line[i] == '\t') {
			i++
		}
		if i >= n {
			return
		}
		switch line[i] {
		case '"':
			vs := i + 1
			i = strEnd(line, vs)
			if i >= n {
				return
			}
			f(key, line[vs:i], true)
			i++
		case '{', '[':
			depth := 0
			for i < n {
				c := line[i]
				if c == '"' {
					i = strEnd(line, i+1)
					if i >= n {
						return
					}
				} else if c == '{' || c == '[' {
					depth++
				} else if c == '}' || c == ']' {
					depth--
					if depth == 0 {
						break
					}
				}
				i++
			}
			i++
		default:
			vs := i
			for i < n && line[i] != ',' && line[i] != '}' {
				i++
			}
			f(key, bytes.TrimSpace(line[vs:i]), false)
		}
	}
}

// strEnd: the index of the quote closing a string that starts at i (len(b) = unterminated).
func strEnd(b []byte, i int) int {
	for i < len(b) {
		switch b[i] {
		case '\\':
			i += 2
			continue
		case '"':
			return i
		}
		i++
	}
	return len(b)
}

// tryTop: a try's (or its landing's) top-level fields.
type tryTop struct {
	kind, path   string
	w, t, tSend  int64
	hasW, ack200 bool
}

func tryTopOf(line []byte) tryTop {
	var x tryTop
	scanTop(line, func(key, val []byte, str bool) {
		switch string(key) {
		case "kind":
			if str {
				x.kind = normKind(string(val))
			}
		case "path":
			if str {
				x.path = strings.ToValidUTF8(string(val), "?")
			}
		case "w":
			if !str {
				if v, err := strconv.ParseInt(string(val), 10, 64); err == nil {
					x.w, x.hasW = v, true
				}
			}
		case "t":
			if !str {
				x.t, _ = strconv.ParseInt(string(val), 10, 64)
			}
		case "t_send":
			if !str {
				x.tSend, _ = strconv.ParseInt(string(val), 10, 64)
			}
		case "ack":
			x.ack200 = !str && string(val) == "200"
		}
	})
	return x
}

// k52Attempt: a sent try (presend_attempt, not dry): its lane, and its kind's count when it is neither T2 nor re-arm.
func (M *Model) k52Attempt(S *Sess, line []byte) {
	x := tryTopOf(line)
	if x.kind != "" && x.kind != "rearm" {
		S.kindRec(x.kind).Sent++
		if x.hasW {
			S.setWinKind(x.w, x.kind)
		}
	}
	M.D52.laneEv(x.path, x.t, 0)
}

// k52Land: a try's landing record. counted: its fee went into the failed tries (as jAttemptLand decided).
func (M *Model) k52Land(S *Sess, line []byte, res string, fee int64, counted bool) {
	x := tryTopOf(line)
	k := x.kind
	if k == "" && x.hasW && len(S.WinKind) > 0 {
		k = S.WinKind[x.w]
	}
	if k != "" && k != "rearm" {
		r := S.kindRec(k)
		r.Res.Add(res, 1)
		if counted {
			r.Fees += fee
			r.FeeN++
		}
	}
	t := x.tSend
	if t == 0 {
		t = x.t
	}
	M.D52.laneEv(x.path, t, 1)
	if res == "unseen" || res == "?" || res == "" {
		M.D52.laneEv(x.path, t, 2)
	}
	if !x.ack200 {
		M.D52.laneEv(x.path, t, 3)
	}
}

// ArmKindAgg: one arm kind over the selected sessions.
type ArmKindAgg struct {
	Kind, Name             string
	Fills, Wins, NReal     int64
	Real, Rent, Fees, FeeN int64
	Net, Sent, Arms        int64
	OpenNow                int64
	Skips, Ends, Res       *OCounter
}

// kindsOf: the kinds other than T2 / re-arm over the sessions, in the order they first appeared. With the re-arm on, T2
// (all - re-arm, splitPS) gives up their part too, so "pre-send T2" stays T2 only.
func kindsOf(sessions []*Sess, t2 *AggPS, raOn, running bool, cur *Sess) []ArmKindAgg {
	var out []ArmKindAgg
	idx := map[string]int{}
	for _, S := range sessions {
		for _, k := range S.KDOrder {
			r := S.KD[k]
			i, ok := idx[k]
			if !ok {
				i = len(out)
				idx[k] = i
				out = append(out, ArmKindAgg{Kind: k, Name: KindName(k), Skips: NewOCounter(), Ends: NewOCounter(), Res: NewOCounter()})
			}
			a := &out[i]
			a.Fills += r.Fills
			a.Wins += r.Wins
			a.NReal += r.NReal
			a.Real += r.Realized
			a.Rent += r.Rent
			a.Fees += r.Fees
			a.FeeN += r.FeeN
			a.Sent += r.Sent
			a.Arms += r.Arms
			if running && S == cur {
				a.OpenNow = int64(len(r.Open))
			}
			a.Skips.Update(r.Skips)
			a.Ends.Update(r.Ends)
			a.Res.Update(r.Res)
		}
	}
	for i := range out {
		a := &out[i]
		a.Net = a.Real + a.Rent - a.Fees
		if raOn {
			t2.Fills -= a.Fills
			t2.Wins -= a.Wins
			t2.NReal -= a.NReal
			t2.Sent -= a.Sent
			t2.Real -= a.Real
			t2.Rent -= a.Rent
			t2.FeesCnt -= a.Fees
			t2.Fees -= a.Fees
			t2.FeeN -= a.FeeN
			t2.Net -= a.Net
		}
	}
	return out
}

// KindRows: every kind's row for the view (T2 = the pre-send total minus every tagged kind; the re-arm when the run has
// one; then the others) and the total. They add up to v.PS.
func (v *View) KindRows() ([]ArmKindAgg, ArmKindAgg) {
	ps := v.PS
	tot := ArmKindAgg{Kind: "total", Name: "total", Fills: ps.Fills, Wins: ps.Wins, NReal: ps.NReal, Real: ps.Real, Rent: ps.Rent,
		Fees: ps.Fees, FeeN: ps.FeeN, Net: ps.Net, Sent: ps.Sent}
	t2 := tot
	t2.Kind, t2.Name = "t2", KindName("t2")
	sub := func(a ArmKindAgg) {
		t2.Fills -= a.Fills
		t2.Wins -= a.Wins
		t2.NReal -= a.NReal
		t2.Real -= a.Real
		t2.Rent -= a.Rent
		t2.Fees -= a.Fees
		t2.FeeN -= a.FeeN
		t2.Net -= a.Net
		t2.Sent -= a.Sent
	}
	rows := []ArmKindAgg{t2}
	if ra := v.RA; ra.On {
		a := ArmKindAgg{Kind: "rearm", Name: KindName("rearm"), Fills: ra.Fills, Wins: ra.Wins, NReal: ra.NReal, Real: ra.Real, Rent: ra.Rent,
			Fees: ra.Fees, FeeN: ra.FeeN, Net: ra.Net, Sent: ra.Sent, Arms: ra.Arms}
		sub(a)
		rows = append(rows, a)
	}
	for _, a := range v.Kinds {
		sub(a)
		rows = append(rows, a)
	}
	rows[0] = t2
	return rows, tot
}

// ------------------------------------------------------------------------------------------------- the accumulator

const (
	laneWin   = int64(15 * 60 * 1e9)
	laneAlert = 20.0 // % unseen or non-200 acks
	laneMinN  = 50   // on at least this many tries
)

// d52Lane: [sent, landing records, unseen, non-200 acks, fills]
type d52Lane struct {
	name string
	n    [5]int64
}

type d52Ev struct {
	t    int64
	lane *d52Lane
	typ  uint8
}

type p52Cell struct {
	Fill bool      `json:"fill"`
	Pnl  []float64 `json:"pnl"`
	Why  string    `json:"why"`
}

// p52Agg: one (row, size) cell over the windows.
type p52Agg struct {
	N, Fills int64
	Pnl      [3]float64
}

type p52Cells map[string]map[int]*p52Agg // size key ("0.35") -> row -> cell

func (c p52Cells) add(cells map[string]p52Cell) {
	for k, x := range cells {
		rs, sz, ok := strings.Cut(k, "|")
		if !ok {
			continue
		}
		row, err := strconv.Atoi(strings.TrimSpace(rs))
		if err != nil {
			continue
		}
		m := c[sz]
		if m == nil {
			m = map[int]*p52Agg{}
			c[sz] = m
		}
		a := m[row]
		if a == nil {
			a = &p52Agg{}
			m[row] = a
		}
		a.N++
		if x.Fill {
			a.Fills++
			for i := 0; i < 3 && i < len(x.Pnl); i++ {
				a.Pnl[i] += x.Pnl[i]
			}
		}
	}
}

// d52Paper: one kind's paper (its _start / _arm / _result records).
type d52Paper struct {
	kind string
	// the start record
	hasStart                   bool
	startMode                  string
	startT                     int64
	cfgSize, cfgK              float64
	unguarded                  bool
	rule                       string
	wallets, listed, failFee   float64
	hasWallets                 bool
	arms, armsLiveW            int64
	armMode, armSkip, armOther *OCounter
	results, resLiveW          int64
	resBy, resMode, resOther   *OCounter
	crossed                    int64
	armedSlots, tries          float64
	tryCost                    float64
	tryFee                     float64
	size                       float64 // the newest result's size (lamports)
	cells, xcells              p52Cells
	xcross                     int64
	lastMode                   string
	lastT                      int64
	bad                        int64
	end                        map[string]any // run_end's totals for the kind (the engine's own sums)
}

func newD52Paper(k string) *d52Paper {
	return &d52Paper{kind: k, armMode: NewOCounter(), armSkip: NewOCounter(), armOther: NewOCounter(), resBy: NewOCounter(),
		resMode: NewOCounter(), resOther: NewOCounter(), cells: p52Cells{}, xcells: p52Cells{}}
}

type d52Ctl struct {
	Val, Src string
	T        int64
}

type d52Change struct {
	T             int64
	Key, Was, Now string
	Refused       bool
	Err           string
}

// D52Acc: the lanes, the paper kinds and the control modes of the whole file (every session, like the Filters tab).
type D52Acc struct {
	lanes    map[string]*d52Lane
	laneOrd  []string
	recent   []d52Ev
	prune    int
	lastT    int64
	paper    map[string]*d52Paper
	paperOrd []string
	mh1      *d53MH1           // dip53: the MH1 paper (nil: no MH1 record)
	mh1L     *d55MH1           // dip55: MH1 LIVE (nil: the run has no MH1 live record)
	sell     *d55Sell          // dip55: the sell arms (nil: no sell stat record)
	wf1      *d56WF1           // dip56: the WF1 log (nil: no WF1 record)
	bt       *d57BT            // dip57: BT1 / BT2 (nil: no BT record)
	ctl      map[string]d52Ctl // dipNN ledger-mode keys: the newest value
	wf1l     *d62WF1           // dip62: WF1 LIVE (nil: no record of it)
	dl       *d62L             // dip62i..l: rival gate, value list, toolmark, run_end parts (nil: none)
	d65      *d65Acc           // dip65: the RUG GUARD's fields / records (nil: none)
	d67      *d67Acc           // dip67: GRAD-DUMP's gd_* records (nil: none)
	d68      *d68Acc           // dip68: PF2's honest landing (pf1_window_end "land"; nil: none)
	d68cx    *d68cxAcc         // dip68: CROWDEXIT's fields / records (nil: none)
	d68mc1   *d68mc1Acc        // dip68: MC1's mc1_* records and kind "mc1" fields (nil: none)
	d87mc3   *d87mc3Acc        // dip87: MC3's mc3_* records and kind "mc3" fields (nil: none)
	d89      *d89Acc           // dip89: BUNDLEBAIT's fields of re-arm arms / skips / fills (nil: none)
	d90      d90Arms           // dip90: the state arms (BOUNCER "bn1", SEER "sr1"): their own records and their kind's live records (nil: none)
	d90g     *d90GateAcc       // dip90 part 3: the GATE TAP's status records (nil: none)
	d91r     *d91RecAcc        // dip91: the RECORD rules' rec_* records (nil: none)
	d93      *d93Acc           // dip93: BOTH's sr1_both_* records (nil: none)
	d94s     *d94Acc           // dip94: the send plan's sp1_* records, the Firedancer sells (nil: none)
	d95p     *d95PoolAcc       // dip95: the POOL arm's pp1_* records (nil: none)
	d98s     *d98Acc           // dip98: SIZE BY FLAGS' records and "fsz" fields, E1's log (nil: none)
	d100s    *d100Acc          // dip100: the SELLER arm's sl1_* records (nil: none)
	d111s    *d111Acc          // dip111: SELLER2's sl2_* records (nil: none)
	d112s    *d112Acc          // dip112: SWEEP's sw1_* records (nil: none)
	d104s    *d104Acc          // dip104: SIZER's sz1_status / run_end part (nil: none)
	d105g    *d105Acc          // dip105: GBX's gbx_status (nil: none)
	d78mc2   *d78mc2Acc        // dip78: MC2's mc2_* records and kind "mc2" fields (nil: none)
	d79      *d79Acc           // dip79: CROWDEXIT2's fields / records, the buy table's records and A/B marks (nil: none)
	d80      *d80Acc           // dip80: the reactive twin test's rtwin_* records (nil: none)
	d81      *d81Acc           // dip81: LC1's lc1_* records (nil: none)
	d82      *d82Acc           // dip82: KESTREL's kestrel_* records (nil: none)
	d69      *d69Acc           // dip69: SCH's sch_* / presend_sch_* records, its lines and kind "sch" records (nil: none)
	do       *d62O             // dip62m..o: the shadow arms SP / DX / HM (nil: none)
	d63      *d63Acc           // dip63: SEND PROFILES, PF1, the PD7 variants' exit keys (nil: none of their lines / records)
	changes  []d52Change       // dip52+ keys' changes (and refusals), the last 12
	front    *OCounter         // dip51 DENSE FRONT: armed windows by kind and "slots:k"
	bad      int64
}

func newD52Acc() *D52Acc {
	return &D52Acc{lanes: map[string]*d52Lane{}, paper: map[string]*d52Paper{}, ctl: map[string]d52Ctl{}, prune: 8192, front: NewOCounter()}
}

// frontArm: a presend_live_arm record with "front": [slots, k] (dip51: the window's first slots pace at k tries per slot).
func (D *D52Acc) frontArm(o Obj) {
	if D == nil {
		return
	}
	f, ok := ListKey(o, "front")
	if !ok || len(f) < 2 || D.front.Len() >= 32 {
		return
	}
	k, _ := StrKey(o, "kind")
	D.front.Add(KindName(normKind(k))+" "+fmt.Sprint(f[0])+":"+fmt.Sprint(f[1]), 1)
}

// laneEv: typ 0 sent, 1 landing record, 2 unseen, 3 non-200 ack, 4 fill.
func (D *D52Acc) laneEv(path string, t int64, typ uint8) {
	if D == nil {
		return
	}
	if path == "" {
		path = "?"
	}
	l := D.lanes[path]
	if l == nil {
		if len(D.lanes) >= 64 { // a garbage file must not grow the table without bound
			return
		}
		l = &d52Lane{name: path}
		D.lanes[path] = l
		D.laneOrd = append(D.laneOrd, path)
	}
	l.n[typ]++
	if !TimeOKi(t) {
		return
	}
	if t > D.lastT {
		D.lastT = t
	}
	D.recent = append(D.recent, d52Ev{t, l, typ})
	if len(D.recent) > D.prune {
		cut := D.lastT - laneWin - int64(60e9)
		keep := D.recent[:0]
		for _, e := range D.recent {
			if e.t >= cut {
				keep = append(keep, e)
			}
		}
		D.recent = keep
		D.prune = max(8192, 2*len(keep))
	}
}

var (
	d52Pre      = []byte("presend_live_")
	d52SufRes   = []byte("_result")
	d52SufArm   = []byte("_arm")
	d52SufStart = []byte("_start")
	// presend_live_<x>_arm / _start records that are NOT an arm kind's paper
	d52NotKind = map[string]bool{"probe": true, "b43": true, "wide": true, "rearm": true, "t2": true, "mh1": true, "bt": true}
	d57Pre     = []byte("presend_live_bt_")
)

// paperEv: "presend_live_<kind>_<suffix>" -> (kind, suffix); kind "" = not such a record.
func paperEv(ev []byte) (string, string) {
	if !bytes.HasPrefix(ev, d52Pre) {
		return "", ""
	}
	mid := ev[len(d52Pre):]
	for _, suf := range [][]byte{d52SufRes, d52SufArm, d52SufStart} {
		if bytes.HasSuffix(mid, suf) && len(mid) > len(suf) {
			k := string(mid[:len(mid)-len(suf)])
			if d52NotKind[k] {
				return "", ""
			}
			return k, string(suf[1:])
		}
	}
	return "", ""
}

func (D *D52Acc) paperOf(k string) *d52Paper {
	p := D.paper[k]
	if p == nil {
		p = newD52Paper(k)
		D.paper[k] = p
		D.paperOrd = append(D.paperOrd, k)
	}
	return p
}

type p52Rec struct {
	Mode       string   `json:"mode"`
	Result     string   `json:"result"`
	ArmedSlots float64  `json:"armed_slots"`
	Tries      float64  `json:"tries"`
	TryCost    float64  `json:"try_cost"`
	TryFee     float64  `json:"try_fee"`
	Size       float64  `json:"size"`
	W          *float64 `json:"w"`
	LiveSkip   *string  `json:"live_skip"`
	ArmedOther *string  `json:"armed_other"`
	T          float64  `json:"t"`
	Dump       *struct {
		Crossed bool `json:"crossed"`
	} `json:"dump"`
	Fills  map[string]p52Cell `json:"fills"`
	Xcross *struct {
		AboveHalf bool               `json:"above_half"`
		Paper     map[string]p52Cell `json:"paper"`
	} `json:"xcross"`
	// the start record
	Cfg *struct {
		Size      float64 `json:"size"`
		K         float64 `json:"k"`
		Unguarded bool    `json:"unguarded"`
		Rule      any     `json:"rule"`
	} `json:"cfg"`
	Wallets *float64 `json:"wallets"`
	Listed  float64  `json:"listed"`
	FailFee float64  `json:"fail_fee"`
}

// decodeLoose: json.Unmarshal that keeps what it could read when a field has another type (false: not JSON at all).
func decodeLoose(line []byte, v any) bool {
	err := json.Unmarshal(line, v)
	if err == nil {
		return true
	}
	_, typeErr := err.(*json.UnmarshalTypeError)
	return typeErr
}

// feed: every record line (cheap for the ones that are not ours).
func (D *D52Acc) feed(ev, line []byte) {
	if D != nil && D.d90Feed(ev, line) { // dip90 (d90arm.go): the state arms' bn1_* / sr1_* records (consumed); their kind's live records and the common paper's status (looked at)
		return
	}
	if D != nil {
		D.d94Look(ev, line) // dip94 (d94sp1.go): "fd_sell" on the exits + that sell's landing (looked at)
		D.d98Look(ev, line) // dip98 (d98size.go): "fsz" on our fills and results (looked at)
	}
	if D != nil && D.d63Feed(ev, line) { // dip63 (d63.go): send_profiles, pf1_*; the profile fields of tries / fills / realized (looked at)
		return
	}
	if D != nil && D.d65Feed(ev, line) { // dip65 (d65.go): rearm_fleetra_tipmap; the rug guard's fields of arms / skips / fills / realized (looked at)
		return
	}
	if D != nil && D.d89Feed(ev, line) { // dip89 (d89bb.go): BUNDLEBAIT's fields of re-arm arms / skips / fills / realized (looked at, never consumed)
		return
	}
	if D != nil && D.d67Feed(ev, line) { // dip67 (d67.go): GRAD-DUMP's gd_* records (consumed)
		return
	}
	if D != nil && D.d68cxFeed(ev, line) { // dip68 (d68cx.go): CROWDEXIT's crowdexit_live (consumed); its fields of fills / tries / landings (looked at)
		return
	}
	if D != nil && D.d68mc1Feed(ev, line) { // dip68 (d68mc1.go): MC1's mc1_* records (consumed); its kind's tries / realized (looked at)
		return
	}
	if D != nil && D.d87mc3Feed(ev, line) { // dip87 (d87mc3.go): MC3's mc3_* records (consumed); its kind's tries / realized (looked at)
		return
	}
	if D != nil && D.d69Feed(ev, line) { // dip69 (d69sch.go): SCH's sch_* / presend_sch_* records (consumed); its kind's live / control records (looked at)
		return
	}
	if D != nil && D.d79Feed(ev, line) { // dip79 (d79.go): crowdexit2_live, buy_alt_table (consumed); crowdexit2 / alt fields of tries / landings / fills (looked at)
		return
	}
	if D != nil && D.d81Feed(ev, line) { // dip81 (d81.go): LC1's lc1_* records (consumed); its ledger-mode records (looked at)
		return
	}
	if D != nil && D.d82Feed(ev, line) { // dip82 (d82.go): KESTREL's kestrel_* records (consumed); its ledger-mode records (looked at)
		return
	}
	if D != nil && D.d80Feed(ev, line) { // dip80 (d80.go): the twin test's rtwin_* records (consumed); its ledger-mode records (looked at)
		return
	}
	if D != nil && D.d78mc2Feed(ev, line) { // dip78 (d78mc2.go): MC2's mc2_* records (consumed); its kind's live tries / realized (looked at)
		return
	}
	if D == nil || len(ev) < 14 || ev[0] != 'p' {
		if string(ev) == "run_end" {
			D.runEnd(line)
		}
		return
	}
	// dip57: every BT record is d57.go's (never a generic paper kind)
	if bytes.HasPrefix(ev, d57Pre) && D.d57Feed(string(ev), line) {
		return
	}
	if D.d62lFeed(string(ev), line) { // dip62i..l (d62l.go)
		return
	}
	if D.d62oFeed(string(ev), line) { // dip62m..o (d62o.go): HM1's read / preload / budget records
		return
	}
	switch string(ev) {
	case "presend_live_ledger_mode":
		D.ledgerMode(line)
		return
	case "presend_live_mh1_start": // dip53: MH1 has its own records (d53.go)
		D.mh1Feed("start", line)
		return
	case "presend_live_mh1":
		D.mh1Feed("", line)
		return
	case "presend_live_mh1_hour":
		D.mh1Feed("hour", line)
		return
	case "presend_live_mh1_live_start", "presend_live_mh1_arm", "presend_live_mh1_budget", "presend_live_mh1_cmp", "presend_live_sell_tip_start",
		"presend_live_sell_stat", "presend_live_realized": // dip55: MH1 LIVE and the sell arms (d55.go)
		if D.d55Feed(string(ev), line) {
			return
		}
	case "presend_live_wf1_start", "presend_live_wf1_trig", "presend_live_wf1_hour": // dip56: the WF1 log (d56.go)
		if D.d56Feed(string(ev), line) {
			return
		}
	case "presend_live_wf1_live_start", "presend_live_wf1_arm", "presend_live_wf1_catch", "presend_live_wf1_cmp", "presend_live_wf1_budget", "presend_live_wf1_lane_probe",
		"presend_live_wf1_lane_probe_done", "presend_live_wf1_reload": // dip62: WF1 LIVE, the list reload (d62.go)
		if D.d62Feed(string(ev), line) {
			return
		}
	}
	k, suf := paperEv(ev)
	if k == "" {
		return
	}
	var r p52Rec
	if !decodeLoose(line, &r) {
		D.bad++
		return
	}
	t := int64(r.T)
	switch suf {
	case "start":
		if r.Cfg == nil && r.Mode == "" { // another module's start record: not an arm kind
			return
		}
		p := D.paperOf(k)
		p.hasStart, p.startMode, p.startT = true, r.Mode, t
		if r.Cfg != nil {
			p.cfgSize, p.cfgK, p.unguarded = r.Cfg.Size, r.Cfg.K, r.Cfg.Unguarded
			if r.Cfg.Rule != nil {
				p.rule = anyStr(r.Cfg.Rule)
			}
		}
		if r.Wallets != nil {
			p.wallets, p.hasWallets = *r.Wallets, true
		}
		p.listed, p.failFee = r.Listed, r.FailFee
		p.note(r.Mode, t)
	case "arm":
		if r.Mode == "" { // not a would-arm of an arm kind
			return
		}
		p := D.paperOf(k)
		p.arms++
		p.armMode.Add(r.Mode, 1)
		if r.W != nil {
			p.armsLiveW++
		}
		if r.LiveSkip != nil {
			p.armSkip.Add(*r.LiveSkip, 1)
		}
		if r.ArmedOther != nil && *r.ArmedOther != "" {
			p.armOther.Add(*r.ArmedOther, 1)
		}
		p.note(r.Mode, t)
	case "result":
		if r.Result == "" && r.Fills == nil {
			return
		}
		p := D.paperOf(k)
		p.results++
		p.resBy.Add(orQ(r.Result), 1)
		p.resMode.Add(orQ(r.Mode), 1)
		if r.W != nil {
			p.resLiveW++
		}
		if r.ArmedOther != nil && *r.ArmedOther != "" {
			p.resOther.Add(*r.ArmedOther, 1)
		}
		if r.Dump != nil && r.Dump.Crossed {
			p.crossed++
		}
		p.armedSlots += r.ArmedSlots
		p.tries += r.Tries
		p.tryCost += r.TryCost
		if r.TryFee > 0 {
			p.tryFee = r.TryFee
		}
		if r.Size > 0 {
			p.size = r.Size
		}
		p.cells.add(r.Fills)
		if r.Xcross != nil {
			p.xcross++
			p.xcells.add(r.Xcross.Paper)
		}
		p.note(r.Mode, t)
	}
}

func orQ(s string) string {
	if s == "" {
		return "?"
	}
	return s
}

func (p *d52Paper) note(mode string, t int64) {
	if mode != "" && t >= p.lastT {
		p.lastMode, p.lastT = mode, t
	}
}

var dipKeyRe = func(k string) (int, bool) { // "dip52" -> 52
	if len(k) < 4 || !strings.HasPrefix(k, "dip") {
		return 0, false
	}
	d := k[3:]
	// dip62d..: a letter after the number ("dip62f" -> 62); anything else after it = not such a key
	if i := len(d) - 1; i > 0 && d[i] >= 'a' && d[i] <= 'z' {
		d = d[:i]
	}
	n, err := strconv.Atoi(d)
	return n, err == nil
}

// ledgerMode: presend_live_ledger_mode {ok, dipNN: {key: value}, was: {dipNN: {key: value}}} (a refusal: ok false, key, err, kept).
func (D *D52Acc) ledgerMode(line []byte) {
	var o map[string]json.RawMessage
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return
	}
	var t int64
	if r, ok := o["t"]; ok {
		var f float64
		if json.Unmarshal(r, &f) == nil {
			t = int64(f)
		}
	}
	if string(bytes.TrimSpace(o["ok"])) == "false" {
		key := rawStr(o["key"])
		if key == "" {
			return
		}
		D.change(d52Change{T: t, Key: key, Was: rawStr(o["kept"]), Now: rawStr(o["kept"]), Refused: true, Err: rawStr(o["err"])})
		return
	}
	var was map[string]map[string]json.RawMessage
	_ = json.Unmarshal(o["was"], &was)
	for dk, raw := range o {
		n, ok := dipKeyRe(dk)
		if !ok {
			continue
		}
		var m map[string]json.RawMessage
		if json.Unmarshal(raw, &m) != nil {
			continue
		}
		if dk == "dip68" { // dip68 MC1: its keys as one object {"mc1": {"mc1": mode, "mc1_thr": ..}} (d68mc1.go; taken out of m)
			D.ctlNested(t, dk, "mc1", m, was[dk])
		}
		if dk == "dip87" { // dip87 MC3: {"mc3": {"mc3": mode, "mc3_thr": ..}} (d87mc3.go; taken out of m)
			D.ctlNested(t, dk, "mc3", m, was[dk])
		}
		if dk == "dip69" { // dip69 SCH: {"sch": {"sch": mode, "sch_size": ..}} (d69sch.go; taken out of m)
			D.ctlNested(t, dk, "sch", m, was[dk])
		}
		if dk == "dip81" { // dip81 LC1: {"lc1": {"lc1": mode, "lc1_k": ..}} (d81.go; taken out of m)
			D.ctlNested(t, dk, "lc1", m, was[dk])
		}
		if dk == "dip82" { // dip82 KESTREL: {"kestrel": {"kestrel": mode, "kestrel_size_sol": ..}} (d82.go; taken out of m)
			D.ctlNested(t, dk, "kestrel", m, was[dk])
		}
		if dk == "dip78" { // dip78 MC2: {"mc2": {"mc2": mode, "mc2_size": ..}} (d78mc2.go; taken out of m)
			D.ctlNested(t, dk, "mc2", m, was[dk])
		}
		// dipmon-go-72: the keys in sorted order (a map's order is random: with more than 12 changes in a journal the change list kept
		// differed run to run: TestD79Golden failed ~40% of runs on dip79 too)
		ks := make([]string, 0, len(m))
		for k := range m {
			ks = append(ks, k)
		}
		sort.Strings(ks)
		for _, k := range ks {
			v := m[k]
			val := fsVal(v)
			D.ctl[k] = d52Ctl{Val: val, Src: dk, T: t}
			if n >= 52 {
				w := ""
				if x, ok := was[dk][k]; ok {
					w = fsVal(x)
				}
				D.change(d52Change{T: t, Key: k, Was: w, Now: val})
			}
		}
	}
}

func (D *D52Acc) change(c d52Change) {
	D.changes = append(D.changes, c)
	if len(D.changes) > 12 {
		D.changes = append([]d52Change(nil), D.changes[len(D.changes)-12:]...)
	}
}

// runEnd: the engine's own totals per paper kind (run_end.presend_live.<kind> or run_end.<kind>, an object with "arms" /
// "results"): shown next to ours.
func (D *D52Acc) runEnd(line []byte) {
	if D == nil {
		return
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return
	}
	look := func(m map[string]any) {
		for k, v := range m {
			x, ok := v.(map[string]any)
			if !ok {
				continue
			}
			_, a := x["arms"]
			_, b := x["results"]
			_, c := x["paper"]
			if a && b && c {
				D.paperOf(k).end = x
			}
		}
	}
	look(o)
	if pl, ok := o["presend_live"].(map[string]any); ok {
		look(pl)
	}
	D.mh1End(o)    // dip53
	D.d55End(o)    // dip55
	D.d56End(o)    // dip56
	D.d62End(o)    // dip62
	D.d62lEnd(o)   // dip62d..l
	D.d57End(o)    // dip57
	D.d63End(o)    // dip63
	D.d65End(o)    // dip65
	D.d89End(o)    // dip89 BUNDLEBAIT
	D.d67End(o)    // dip67
	D.d68cxEnd(o)  // dip68 CROWDEXIT
	D.d68mc1End(o) // dip68 MC1
	D.d87mc3End(o) // dip87 MC3
	D.d69End(o)    // dip69 SCH
	D.d78mc2End(o) // dip78 MC2
	D.d79End(o)    // dip79 CROWDEXIT2 / the buy table
	D.d80End(o)    // dip80 the twin test
	D.d81End(o)    // dip81 LC1
	D.d82End(o)    // dip82 KESTREL
	// dip90 BOUNCER / SEER (the line too: their part is decoded with its numbers as written)
	D.d90End(o, line)
	D.d93End()
	D.d90GateEnd(o, line) // dip90 part 3
	D.d91End(o, line)     // dip91
	D.d94End(o, line)     // dip94
	D.d95End(o, line)     // dip95
	D.d98End(o, line)     // dip98
	D.d100End(o, line)    // dip100
	D.d111End(o, line)    // dip111
	D.d112End(o, line)    // dip112
	D.d104End(o, line)    // dip104
}

// ------------------------------------------------------------------------------------------------- report

// D52Report: the dip52 sections (snapshot lines, the Stats tab's panels, the JSON object).
type D52Report struct {
	Sections []*D43Section
	Any52    bool // the run has a dip52 arm kind / paper record / control key (older runs: false)
}

var p52Rows = []int{5, 10, 20, 40, 80, 150, -1}

func rowName(r int) string {
	if r == -1 {
		return "next"
	}
	return strconv.Itoa(r)
}

func sizeKeyOf(cells p52Cells, lam float64) string {
	if lam > 0 {
		want := lam / 1e9
		for k := range cells {
			if f, err := strconv.ParseFloat(k, 64); err == nil && f-want < 1e-9 && want-f < 1e-9 {
				return k
			}
		}
	}
	ks := sizeKeys(cells)
	if lam <= 0 && len(ks) > 0 {
		return ks[0]
	}
	return ""
}

func sizeKeys(cells p52Cells) []string {
	ks := make([]string, 0, len(cells))
	for k := range cells {
		ks = append(ks, k)
	}
	sort.Slice(ks, func(i, j int) bool {
		a, _ := strconv.ParseFloat(ks[i], 64)
		b, _ := strconv.ParseFloat(ks[j], 64)
		if a != b {
			return a < b
		}
		return ks[i] < ks[j]
	})
	return ks
}

func rowsOf(m map[int]*p52Agg) []int {
	seen := map[int]bool{}
	var out []int
	for _, r := range p52Rows {
		if m[r] != nil {
			out = append(out, r)
			seen[r] = true
		}
	}
	var rest []int
	for r := range m {
		if !seen[r] {
			rest = append(rest, r)
		}
	}
	sort.Ints(rest)
	return append(out, rest...)
}

func pct1(n, d float64) string {
	if d == 0 {
		return G.Dash
	}
	return F(100*n/d, 1) + "%"
}

func cellsJSON(m map[int]*p52Agg) *JObj {
	o := &JObj{}
	for _, r := range rowsOf(m) {
		a := m[r]
		o.Set(rowName(r), (&JObj{}).Set("windows", a.N).Set("fills", a.Fills).Set("x1.0", PyFloat(round6(a.Pnl[0]))).
			Set("x0.8", PyFloat(round6(a.Pnl[1]))).Set("x0.6", PyFloat(round6(a.Pnl[2]))))
	}
	return o
}

func counterKV(c *OCounter) string {
	if c == nil || c.Len() == 0 {
		return "none"
	}
	return CounterText(c, nil)
}

func (D *D52Acc) secKinds(v *View) *D43Section {
	if !v.PS.Active {
		return nil
	}
	rows, tot := v.KindRows()
	s := &D43Section{Key: "kinds", Title: "P&L BY ARM KIND (real; the rows add up to the run's pre-send: realized + rent back - failed tries)", JSON: &JObj{}}
	hdr := PadRight("kind", 8) + PadLeft("fills", 6) + PadLeft("wins", 6) + PadLeft("realized", 11) + PadLeft("rent back", 11) +
		PadLeft("failed tries", 14) + PadLeft("(n)", 10) + PadLeft("net", 11) + PadLeft("tries sent", 12)
	s.Lines = append(s.Lines, hdr)
	s.Pre = append(s.Pre, 0)
	one := func(a ArmKindAgg) {
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, PadRight(a.Name, 8)+PadLeft(Itoa(a.Fills), 6)+PadLeft(Itoa(a.Wins), 6)+PadLeft(SolS(a.Real), 11)+PadLeft(SolS(a.Rent), 11)+
			PadLeft(SolS(-a.Fees), 14)+PadLeft("("+IC(a.FeeN)+")", 10)+PadLeft(SolS(a.Net), 11)+PadLeft(IC(a.Sent), 12))
	}
	ks := []any{}
	for _, a := range rows {
		one(a)
		ks = append(ks, (&JObj{}).Set("kind", a.Kind).Set("name", a.Name).Set("fills", a.Fills).Set("wins", a.Wins).Set("realized_n", a.NReal).
			Set("realized", a.Real).Set("rent", a.Rent).Set("fees", a.Fees).Set("failed_tries", a.FeeN).Set("net", a.Net).Set("sent", a.Sent))
	}
	one(tot)
	s.JSON.Set("rows", ks)
	s.JSON.Set("total", (&JObj{}).Set("fills", tot.Fills).Set("wins", tot.Wins).Set("realized", tot.Real).Set("rent", tot.Rent).Set("fees", tot.Fees).
		Set("failed_tries", tot.FeeN).Set("net", tot.Net).Set("sent", tot.Sent))
	if d := tot.Fees - v.PS.FeesCnt; d != 0 {
		s.Lines = append(s.Lines, "failed tries: the total is the engine's larger counter ("+feeS(tot.Fees)+" vs "+feeS(v.PS.FeesCnt)+" counted from the records); the difference sits in the T2 row")
	}
	if D.front.Len() > 0 { // dip51
		s.Lines = append(s.Lines, "dense front (dip51; windows armed with \"front\" slots:k, whole file): "+counterKV(D.front))
		s.JSON.Set("dense_front", D.front.JSON())
	}
	for _, a := range v.Kinds { // a tagged kind's own windows and tries (PD7 live, a later kind)
		l := a.Name + " live: tries sent " + IC(a.Sent)
		if a.Res.Len() > 0 {
			l += " " + G.Sep + " landings: " + counterKV(a.Res)
		}
		if a.Arms > 0 {
			l += " " + G.Sep + " windows armed " + IC(a.Arms)
		}
		if a.Ends.Len() > 0 {
			l += " " + G.Sep + " window ends: " + counterKV(a.Ends)
		}
		if a.Skips.Len() > 0 {
			l += " " + G.Sep + " skips: " + counterKV(a.Skips)
		}
		if a.NReal != a.Fills {
			l += " " + G.Sep + " realized records " + Itoa(a.NReal)
		}
		s.Lines = append(s.Lines, l)
		s.JSON.Set(a.Kind+"_live", (&JObj{}).Set("landings", a.Res.JSON()).Set("ends", a.Ends.JSON()).Set("skips", a.Skips.JSON()).Set("arms", a.Arms))
	}
	return s
}

func (D *D52Acc) secPaper(p *d52Paper) *D43Section {
	if p.arms == 0 && p.results == 0 && !p.hasStart && p.end == nil {
		return nil
	}
	name := KindName(p.kind)
	s := &D43Section{Key: "paper_" + p.kind, Title: name + " PAPER (log records of kind \"" + p.kind + "\": PAPER, never part of the run total)", JSON: &JObj{}}
	J := s.JSON
	J.Set("kind", p.kind).Set("paper", true)
	size := p.size
	if size <= 0 {
		size = p.cfgSize
	}
	head := "PAPER " + G.Sep + " mode " + strings.ToUpper(orQ(p.lastMode))
	if size > 0 {
		head += " " + G.Sep + " size " + F(size/1e9, 3) + " SOL"
	}
	if p.cfgK > 0 {
		head += " " + G.Sep + " " + G0(p.cfgK) + " tries per armed slot"
	}
	if p.hasWallets {
		head += " " + G.Sep + " list " + IC(int64(p.wallets)) + " wallets (" + IC(int64(p.listed)) + " listed)"
	}
	if p.unguarded {
		head += " " + G.Sep + " UNGUARDED (no holder check)"
	}
	if p.rule != "" {
		head += " " + G.Sep + " rule " + p.rule
	}
	s.Lines = append(s.Lines, head)
	J.Set("mode", optStr(p.lastMode)).Set("size", PyFloat(size)).Set("arms", p.arms).Set("arms_by_mode", p.armMode.JSON()).Set("windows", p.results).
		Set("results", p.resBy.JSON()).Set("results_by_mode", p.resMode.JSON())
	dumps := float64(p.resBy.Get("dump"))
	l := "would-arms " + IC(p.arms)
	if p.armMode.Len() > 0 {
		l += " (" + counterKV(p.armMode) + ")"
	}
	l += " " + G.Sep + " windows ended " + IC(p.results)
	if p.results > 0 {
		l += ": " + counterKV(p.resBy) + " " + G.Sep + " hit rate (dumps / windows) " + pct1(dumps, float64(p.results)) +
			" " + G.Sep + " price limit crossed " + IC(p.crossed) + " (" + pct1(float64(p.crossed), float64(p.results)) + ")"
	}
	s.Lines = append(s.Lines, l)
	J.Set("dumps", int64(dumps)).Set("crossed", p.crossed)
	if p.results > 0 {
		fee := ""
		if p.tryFee > 0 {
			fee = " at " + IC(int64(p.tryFee)) + " lamports each"
		}
		s.Lines = append(s.Lines, "armed slots "+IC(int64(p.armedSlots))+" ("+F(p.armedSlots/float64(p.results), 1)+" per window) "+G.Sep+" would-send tries "+
			IC(int64(p.tries))+", cost "+F(p.tryCost, 6)+" SOL if every try lands and fails"+fee)
	}
	J.Set("armed_slots", int64(p.armedSlots)).Set("tries", int64(p.tries)).Set("try_cost", PyFloat(round6(p.tryCost)))
	sk := sizeKeyOf(p.cells, size)
	table := func(title string, m map[int]*p52Agg, net bool) {
		s.Lines = append(s.Lines, title)
		h := "  " + PadRight("row", 6) + PadLeft("fills", 6) + PadLeft("x1.0", 10) + PadLeft("x0.8", 10) + PadLeft("x0.6", 10)
		if net {
			h += PadLeft("x1.0 - tries", 14) + PadLeft("x0.8 - tries", 14)
		}
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, h)
		for _, r := range rowsOf(m) {
			a := m[r]
			x := "  " + PadRight(rowName(r), 6) + PadLeft(Itoa(a.Fills), 6) + PadLeft(FS(a.Pnl[0], 4), 10) + PadLeft(FS(a.Pnl[1], 4), 10) + PadLeft(FS(a.Pnl[2], 4), 10)
			if net {
				x += PadLeft(FS(a.Pnl[0]-p.tryCost, 4), 14) + PadLeft(FS(a.Pnl[1]-p.tryCost, 4), 14)
			}
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, x)
		}
	}
	if sk != "" {
		table("PAPER gross at "+sk+" SOL by position row behind the dump (row \"next\" = the next slot; followers x1.0 / x0.8 / x0.6; SOL):", p.cells[sk], true)
		J.Set("size_key", sk).Set("rows", cellsJSON(p.cells[sk]))
	}
	os := &JObj{}
	for _, k := range sizeKeys(p.cells) {
		if k == sk {
			continue
		}
		var ps []string
		for _, r := range []int{10, 20} {
			if a := p.cells[k][r]; a != nil {
				ps = append(ps, "row "+rowName(r)+": "+Itoa(a.Fills)+" fills, x1.0 "+FS(a.Pnl[0], 4)+", x0.8 "+FS(a.Pnl[1], 4))
			}
		}
		s.Lines = append(s.Lines, "PAPER at the other size in the records, "+k+" SOL: "+strings.Join(ps, " | "))
		os.Set(k, cellsJSON(p.cells[k]))
	}
	if len(os.Keys) > 0 {
		J.Set("other_sizes", os)
	}
	xj := (&JObj{}).Set("windows", p.xcross)
	if p.results > 0 {
		l := "limit met with the holder ABOVE half (xcross = what a try WITHOUT the holder check would have bought): " + IC(p.xcross) + " windows"
		xk := sizeKeyOf(p.xcells, size)
		if p.xcross > 0 && xk != "" {
			var ps []string
			for _, r := range rowsOf(p.xcells[xk]) {
				a := p.xcells[xk][r]
				if r == 10 || r == 20 || a.Fills > 0 {
					ps = append(ps, "row "+rowName(r)+": "+Itoa(a.Fills)+" fills, x1.0 "+FS(a.Pnl[0], 4)+", x0.8 "+FS(a.Pnl[1], 4))
				}
			}
			l += " " + G.Sep + " their PAPER at " + xk + " SOL: " + strings.Join(ps, " | ")
			xj.Set("size_key", xk).Set("rows", cellsJSON(p.xcells[xk]))
		}
		s.Lines = append(s.Lines, l)
	}
	J.Set("xcross", xj)
	var ex []string
	if p.resOther.Len() > 0 {
		ex = append(ex, "windows on a token another kind had armed: "+counterKV(p.resOther))
	} else if p.armOther.Len() > 0 {
		ex = append(ex, "would-arms on a token another kind had armed: "+counterKV(p.armOther))
	}
	if p.armsLiveW > 0 || p.armSkip.Len() > 0 {
		x := "live windows armed " + IC(p.armsLiveW)
		if p.armSkip.Len() > 0 {
			x += ", NOT armed live: " + counterKV(p.armSkip)
		}
		ex = append(ex, x)
	}
	if len(ex) > 0 {
		s.Lines = append(s.Lines, strings.Join(ex, " "+G.Sep+" "))
	}
	J.Set("live_windows", p.armsLiveW).Set("live_skips", p.armSkip.JSON()).Set("armed_other", p.resOther.JSON())
	if e := p.end; e != nil {
		l := "engine at the end: arms " + anyStr(e["arms"]) + ", tries " + anyStr(e["tries"]) + ", try cost " + anyStr(e["try_cost"])
		if pp, ok := e["paper"].(map[string]any); ok {
			for _, rk := range []string{"row10", "row20"} {
				if c, ok := pp[rk].(map[string]any); ok {
					l += " " + G.Sep + " " + rk + " " + anyStr(c["fills"]) + " fills x1.0 " + anyStr(c["x1.0"]) + " x0.8 " + anyStr(c["x0.8"])
				}
			}
		}
		if lv, ok := e["live"].(map[string]any); ok {
			l += " " + G.Sep + " live windows " + anyStr(lv["windows"]) + ", fills " + anyStr(lv["fills"])
		}
		s.Lines = append(s.Lines, l)
		J.Set("engine_end", JSONCompact(e))
	}
	if p.bad > 0 {
		s.Lines = append(s.Lines, "unreadable records "+IC(p.bad))
	}
	return s
}

// laneRow: one lane's whole-run and last-15-min numbers.
type laneRow struct {
	Name     string
	All, Win [5]int64
	Alert    bool
}

func (D *D52Acc) laneRows() []laneRow {
	win := map[*d52Lane]*[5]int64{}
	cut := D.lastT - laneWin
	for _, e := range D.recent {
		if e.t > cut {
			x := win[e.lane]
			if x == nil {
				x = &[5]int64{}
				win[e.lane] = x
			}
			x[e.typ]++
		}
	}
	names := append([]string(nil), D.laneOrd...)
	sort.Strings(names)
	var out []laneRow
	for _, n := range names {
		l := D.lanes[n]
		r := laneRow{Name: n, All: l.n}
		if x := win[l]; x != nil {
			r.Win = *x
		}
		if lands := r.Win[1]; r.Win[0] >= laneMinN && lands > 0 {
			un, bad := 100*float64(r.Win[2])/float64(lands), 100*float64(r.Win[3])/float64(lands)
			r.Alert = un >= laneAlert || bad >= laneAlert
		}
		out = append(out, r)
	}
	return out
}

func (D *D52Acc) secLanes() *D43Section {
	rows := D.laneRows()
	if len(rows) == 0 {
		return nil
	}
	s := &D43Section{Key: "lanes", Title: "LANES (sent / unseen / non-200 acks / fills per send lane: the whole run | the last 15 min of the file)", JSON: &JObj{}}
	s.Pre = append(s.Pre, 0)
	s.Lines = append(s.Lines, PadRight("lane", 18)+PadLeft("sent", 8)+PadLeft("unseen", 8)+PadLeft("bad-ack", 9)+PadLeft("fills", 6)+" |"+
		PadLeft("15m sent", 9)+PadLeft("unseen", 8)+PadLeft("bad-ack", 9)+PadLeft("fills", 6))
	part := func(x [5]int64, w int) string {
		return PadLeft(IC(x[0]), w) + PadLeft(pct1(float64(x[2]), float64(x[1])), 8) + PadLeft(pct1(float64(x[3]), float64(x[1])), 9) + PadLeft(Itoa(x[4]), 6)
	}
	js := []any{}
	var alerts []string
	for _, r := range rows {
		s.Pre = append(s.Pre, len(s.Lines))
		if r.Alert {
			if s.Tones == nil {
				s.Tones = map[int]string{}
			}
			s.Tones[len(s.Lines)] = "warn"
			alerts = append(alerts, "ALERT "+r.Name+": last 15 min "+IC(r.Win[0])+" tries, unseen "+pct1(float64(r.Win[2]), float64(r.Win[1]))+", non-200 acks "+
				pct1(float64(r.Win[3]), float64(r.Win[1])))
		}
		s.Lines = append(s.Lines, PadRight(r.Name, 18)+part(r.All, 8)+" |"+part(r.Win, 9))
		o := func(x [5]int64) *JObj {
			return (&JObj{}).Set("sent", x[0]).Set("landings", x[1]).Set("unseen", x[2]).Set("bad_ack", x[3]).Set("fills", x[4])
		}
		js = append(js, (&JObj{}).Set("lane", r.Name).Set("run", o(r.All)).Set("last_15m", o(r.Win)).Set("alert", r.Alert))
	}
	if D.lastT != 0 {
		s.Lines = append(s.Lines, "15 min window ends at the newest try in the file, "+T12(float64(D.lastT), true)+" PKT "+G.Sep+" unseen / bad-ack: share of the lane's landing records "+
			G.Sep+" ALERT rule: >= 50 tries with unseen or non-200 acks >= 20%")
	}
	for _, a := range alerts {
		if s.Tones == nil {
			s.Tones = map[int]string{}
		}
		s.Tones[len(s.Lines)] = "neg"
		s.Lines = append(s.Lines, a)
	}
	s.JSON.Set("rows", js).Set("window_end", D.lastT).Set("alerts", anyList(alerts))
	return s
}

var modeWords = []string{"live", "log", "off"}

func (D *D52Acc) secControl(v *View, M *Model) *D43Section {
	A := M.V5
	s := &D43Section{Key: "control", Title: "CONTROL STATE (the newest filter state's hot keys by mode; lock, kill switch, pause)", JSON: &JObj{}}
	J := s.JSON
	by := map[string][]string{}
	nOther := 0
	if A != nil && A.fsAny {
		for k, r := range A.fsCur {
			m := strings.ToLower(rawStr(r))
			if m == "live" || m == "log" || m == "off" {
				by[m] = append(by[m], k)
			} else {
				nOther++
			}
		}
		s.Lines = append(s.Lines, fmt.Sprintf("filter state fv %d (%s) %s set %s (%s) %s %d mode keys, %d value keys (the values: FILTER STATE)", A.fv, A.fh, G.Sep,
			T12(float64(A.fsT), true), A.fsSrc, G.Sep, len(by["live"])+len(by["log"])+len(by["off"]), nOther))
		mj := &JObj{}
		for _, m := range modeWords {
			ks := by[m]
			sort.Strings(ks)
			if len(ks) > 0 {
				s.Lines = append(s.Lines, strings.ToUpper(m)+" ("+strconv.Itoa(len(ks))+"): "+strings.Join(ks, " "))
			}
			mj.Set(m, anyList(ks))
		}
		J.Set("fv", A.fv).Set("modes", mj)
		// dip78: the re-arm check's blocklist rule (only once "blocklist_rearm" was set)
		if r, ok := A.fsCur["blocklist_rearm"]; ok {
			s.Lines = append(s.Lines, "RA blocklist (live|log) (key \"blocklist_rearm\"): "+strings.ToUpper(rawStr(r))+" (log = a listed wallet no longer skips the re-arm check: the window arms, bl_would recorded)")
			J.Set("blocklist_rearm", rawStr(r))
		}
		// dip110: RE-ARM's own mode of the per-order blocklist (only once "blocklist_send_ra" was set)
		if r, ok := A.fsCur["blocklist_send_ra"]; ok {
			s.Lines = append(s.Lines, "RA per-order blocklist (key \"blocklist_send_ra\"): "+strings.ToUpper(rawStr(r))+" (live = no order of RE-ARM's while a listed wallet holds the coin, log = counted, sent; T2, BOTH and SELLER keep \"blocklist_send\")")
			J.Set("blocklist_send_ra", rawStr(r))
		}
	}
	// every paper kind's mode (predl7: off | log | live): the newest of the filter state, the ledger-mode record, the kind's
	// own records
	keys := append([]string(nil), D.paperOrd...)
	for k, c := range D.ctl {
		if n, ok := dipKeyRe(c.Src); ok && n >= 52 && D.paper[k] == nil {
			keys = append(keys, k)
		}
	}
	for _, fk := range []string{"predl7", "mh1", "wf1"} { // a kind known only from the filter state or its own (non-generic) records
		if D.paper[fk] != nil {
			continue
		}
		if _, ok := D.ctl[fk]; ok {
			continue
		}
		inFs := false
		if A != nil && A.fsAny {
			_, inFs = A.fsCur[fk]
		}
		if inFs || (fk == "mh1" && D.mh1 != nil) {
			keys = append(keys, fk)
		}
	}
	sort.Strings(keys[len(D.paperOrd):])
	kj := &JObj{}
	for _, k := range keys {
		mode, src, t := "", "", int64(0)
		if p := D.paper[k]; p != nil && p.lastMode != "" {
			mode, src, t = p.lastMode, "its records", p.lastT
		}
		if k == "mh1" && D.mh1 != nil && D.mh1.lastMode != "" {
			mode, src, t = D.mh1.lastMode, "its records", D.mh1.lastT
		}
		if c, ok := D.ctl[k]; ok && c.T >= t {
			mode, src, t = c.Val, "control file", c.T
		}
		if A != nil && A.fsAny {
			if r, ok := A.fsCur[k]; ok && A.fsT >= t {
				mode, src, t = rawStr(r), "filter state", A.fsT
			}
		}
		l := ctlName(k) + " (key \"" + k + "\"): " + strings.ToUpper(orQ(mode))
		if k == "buy_alt" || d90PathKey(k) { // dip79: an address: as written (base58 is case-sensitive); dip90: a state arm's file paths
			l = ctlName(k) + " (key \"" + k + "\"): " + orQ(mode)
		}
		if t != 0 {
			l += " " + G.Sep + " since " + T12(float64(t), true) + " (" + src + ")"
		}
		var ch []string
		for _, c := range D.changes {
			if c.Key != k {
				continue
			}
			if c.Refused {
				ch = append(ch, T12(float64(c.T), false)+" REFUSED ("+c.Err+"), stays "+c.Was)
			} else {
				ch = append(ch, T12(float64(c.T), false)+" "+orQ(c.Was)+" -> "+c.Now)
			}
		}
		if len(ch) > 0 {
			l += " " + G.Sep + " changes: " + strings.Join(ch, ", ")
		}
		s.Lines = append(s.Lines, l)
		kj.Set(k, (&JObj{}).Set("mode", optStr(mode)).Set("since", t).Set("src", src))
	}
	if len(keys) > 0 {
		J.Set("kinds", kj)
	}
	if L := v.Lock; L.On {
		src := "engine"
		if !L.Engine {
			src = "est."
		}
		l := "profit lock: give back " + L.LockSetting() + " " + G.Sep + " peak " + SolS(L.Peak) + " " + G.Sep + " floor " + SolS(L.Floor) + " " + G.Sep + " run P&L " +
			SolS(L.PnL) + " (" + src + ") " + G.Sep + " " + F(float64(L.Dist)/LAM, 3) + " SOL above the floor"
		if L.Fired {
			l += " " + G.Sep + " FIRED (peak " + SolS(L.FirePeak) + ", floor " + SolS(L.FireFloor) + ")"
		}
		s.Lines = append(s.Lines, l)
		J.Set("lock", (&JObj{}).Set("peak", L.Peak).Set("floor", L.Floor).Set("pnl", L.PnL).Set("dist", L.Dist).Set("fired", L.Fired).Set("engine", L.Engine))
	}
	if v.HasKillLevel {
		l := "kill switch: below " + F(float64(v.KillLevel)/LAM, 4) + " SOL"
		if v.HasEstNow {
			l += " " + G.Sep + " wallet est. " + F(float64(v.EstNow)/LAM, 4)
		}
		if v.HasKillDist {
			l += " " + G.Sep + " " + F(float64(v.KillDist)/LAM, 3) + " SOL away"
		}
		s.Lines = append(s.Lines, l)
		J.Set("kill", (&JObj{}).Set("level", v.KillLevel).Set("dist", optInt(v.KillDist, v.HasKillDist)))
	}
	if v.V5 != nil && v.V5.Pause != nil {
		P := v.V5.Pause
		st := "inactive"
		if P.Active {
			st = "ACTIVE (no new arms)"
		}
		l := "pause window: " + orDash(P.Window) + " PKT " + G.Sep + " " + st + " " + G.Sep + " manual pause " + orDash(P.Manual)
		if P.NextStart != 0 && !P.Active {
			l += " " + G.Sep + " next start " + T12(float64(P.NextStart), false)
		}
		if P.NextEnd != 0 && P.Active {
			l += " " + G.Sep + " ends " + T12(float64(P.NextEnd), false)
		}
		s.Lines = append(s.Lines, l)
		J.Set("pause", (&JObj{}).Set("window", P.Window).Set("active", P.Active).Set("manual", P.Manual))
	}
	if v.TradeState != "" {
		s.Lines = append(s.Lines, "trading: "+v.TradeState)
	}
	if len(s.Lines) == 0 {
		return nil
	}
	return s
}

// Report: the dip52 sections for the view (nil with DIPMON_V3=1).
func (D *D52Acc) Report(v *View, M *Model) *D52Report {
	if NoV4 || D == nil {
		return nil
	}
	R := &D52Report{Any52: len(v.Kinds) > 0 || len(D.paperOrd) > 0 || D.mh1 != nil || D.mh1L != nil || D.sell != nil || D.wf1 != nil || D.bt != nil || D.dl != nil || D.do != nil || D.any63() || D.d69 != nil || D.d90 != nil || D.d90g != nil || D.d91r != nil || D.d93 != nil}
	for k, c := range D.ctl {
		_ = k
		if n, ok := dipKeyRe(c.Src); ok && n >= 52 {
			R.Any52 = true
		}
	}
	add := func(s *D43Section) {
		if s != nil {
			R.Sections = append(R.Sections, s)
		}
	}
	add(D.secKinds(v))
	for _, k := range D.paperOrd {
		add(D.secPaper(D.paper[k]))
	}
	add(D.secMH1())      // dip53
	add(D.secMH1Live(v)) // dip55
	add(D.secSell())     // dip55
	add(D.secWF1())      // dip56
	add(D.secWF1Live())  // dip62
	add(D.secD62L())     // dip62i..l
	add(D.secD62O())     // dip62m..o
	add(D.secSend63(M))  // dip63
	add(D.secPF163())    // dip63
	add(D.secD65())      // dip65
	add(D.secD89BB())    // dip89
	add(D.secD67())      // dip67
	add(D.secD68())      // dip68
	add(D.secD68CX())    // dip68
	add(D.secD68MC1())   // dip68
	add(D.secD87MC3())   // dip87
	add(D.secD69(v))     // dip69
	add(D.secD78MC2())   // dip78
	add(D.secD79())      // dip79
	add(D.secD80())      // dip80
	add(D.secD81())      // dip81
	add(D.secD82())      // dip82
	add(D.secBT())       // dip57
	add(D.secBTLive(v))  // dip57
	// dip90: BOUNCER, SEER (each only when the journal has a record of it)
	for i := range d90Specs {
		add(D.secD90(&d90Specs[i]))
	}
	add(D.secD90Gate())    // dip90 part 3
	add(D.secD93Both())    // dip93
	add(D.secD91Rec())     // dip91
	add(D.secD94Sp1())     // dip94
	add(D.secD94Fd())      // dip94
	add(D.secD95Pool())    // dip95
	add(D.secD98Size())    // dip98
	add(D.secD100Seller()) // dip100
	add(D.secD111Sl2())    // dip111
	add(D.secD112Sweep())  // dip112
	add(D.secD104Sizer())  // dip104
	add(D.secD105Gbx())    // dip105
	add(D.secLanes())
	add(D.secControl(v, M))
	return R
}

// d52Text: the snapshot's dip52 lines.
func d52Text(v *View) []string {
	R := v.D52
	if R == nil {
		return nil
	}
	var out []string
	for _, s := range R.Sections {
		out = append(out, "dip52     "+s.Title)
		for _, l := range s.Lines {
			out = append(out, "          "+l)
		}
	}
	return out
}

// d52JSON: the snapshot JSON's "dip52" object.
func d52JSON(v *View, d *JObj) {
	R := v.D52
	if R == nil || len(R.Sections) == 0 {
		return
	}
	o := &JObj{}
	for _, s := range R.Sections {
		o.Set(s.Key, s.JSON)
	}
	d.Set("dip52", o)
}

// kindTopLines: the snapshot's P&L lines of the kinds other than T2 / re-arm (under the "re-arm" line; none on older runs).
func kindTopLines(v *View, m func(int64) string) []string {
	var out []string
	for _, a := range v.Kinds {
		l := PadRight(a.Name, 10) + PadRight(m(a.Net), 32) + "  " + Itoa(a.Fills) + " fills, " + Itoa(a.Wins) + " wins | realized " + SolS(a.Real) +
			", rent back " + SolS(a.Rent) + ", failed tries " + SolS(-a.Fees) + " (" + IC(a.FeeN) + ")"
		if !v.RA.On {
			l += " (inside the pre-send line above)"
		}
		out = append(out, l)
	}
	return out
}
