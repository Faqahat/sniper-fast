package core

// dip63 (engine 12-05, dipmon-go-63): two Stats blocks and the PD7 variants' exit keys. A run without dip63's lines / records (every
// dip62s run) has neither block, the PD7 line and the snapshot / JSON exactly as before.
//
// SEND PROFILES (per-arm send recipes from a profile file; hot keys send_<arm> / send_<arm>_ab; the lean interlock send_lean_ok):
//   the file          send_profiles {ok, id, names, path, profiles} / {ok: false, err, path} and the "SEND PROFILES loaded / REFUSED" lines
//   the counts        the DIP status line's "| SEND dip63: profiles N id X | arms ... | HELD ... | tries/rate_skip/landed/fills k a/b/c/d
//                     [setups n], ..." (the engine's own counters per "<arm>/<profile|base>[#cell]"; run_end send_profiles.counts)
//   the landing       presend_live_fill.tx_behind / trig (txs between the trigger and our fill in its slot; null = next slot)
//   the bill          presend_attempt_land res != ok with a fee, by the try's arm x sp x sp_cell; a lean setup's land record (kind "setup")
//   realized          presend_live_realized joined on the window of the fill; reactive (regular / lr1): the trades of the fired mints
//   the keys          presend_live_ledger_mode dip63 (D.ctl: send_*, send_lean_ok), the change / refusal / HELD lines
//   lean setups       the status part "| SEND63 setups N ok N failed N unseen N lean N | setup fees X close fees Y SOL"
// PF1 (the payer first-dump arm): the "PF1 status:" line (every status tick), "PF1 BUDGET REACHED", "PF1 MODEL / PAYER TABLE ...",
//   "PF1 FILES DO NOT FIT" lines, pf1_files / pf1_budget / pf1_paper records, the pf1* key refusals, run_end.pf1. PF1's real money is
//   its own arm kind "pf1" (the PF1 row of P&L BY ARM KIND); its paper rows are never part of the run total.
// PD7 exits: "pd7v6_exit_slots" / "pd7v4_exit_slots" (dip63 keys; absent = 1 / 2): the PD7 VALUE LIST line of the dip62i..l block.

import (
	"bytes"
	"encoding/json"
	"regexp"
	"sort"
	"strconv"
	"strings"
)

// d63Arms: the engine's arms in its order (sendctl ARMS; dip69 adds "sch" last).
var d63Arms = []string{"t2", "rearm", "pd7", "split", "devx", "hm1", "mh1", "bt", "wf1", "pf1", "regular", "lr1", "sch"}

func d63ArmIx(a string) int {
	for i, x := range d63Arms {
		if x == a {
			return i
		}
	}
	return len(d63Arms)
}

// d63Arm: a pre-send record's "kind" -> its arm (pssend63::arm_k: every other kind, T2 included, is T2).
func d63Arm(kind string) string {
	switch kind {
	case "rearm", "split", "devx", "hm1", "mh1", "wf1", "pf1", "sch": // dip69: an SCH window is its own arm (ArmK::Sch, "send_sch")
		return kind
	case "predl7", "pd7v6", "pd7v4":
		return "pd7"
	case "bt1", "bt2":
		return "bt"
	}
	if d90ByKind[kind] != nil { // dip90: a state arm's window (BOUNCER / SEER): its own rows ("bn1/<profile>"), never T2's and never the re-arm's (the engine sends it with the re-arm arm's profile)
		return kind
	}
	return "t2"
}

// d63Key: the engine's counter key "<arm>/<profile or base>[#cell]".
func d63Key(arm, sp string, cell *float64) string {
	k := arm + "/" + sp
	if cell != nil {
		k += "#" + strconv.FormatInt(int64(*cell), 10)
	}
	return k
}

// d63Row: one arm x profile / cell.
type d63Row struct {
	cnt      [5]int64 // the engine's counters: tries, rate_skip, landed, fills, setups
	hasCnt   bool
	fills    int64   // fill records
	tb       []int64 // tx_behind of the fills in their trigger's slot
	next     int64   // fills whose trigger is in an earlier slot
	noTrig   int64   // fills with no trigger found
	failN    int64   // failed tries (land res != ok with a fee)
	bill     int64   // their fees + the lean setups' fees (lamports)
	setupN   int64   // lean setups' land records
	rzN      int64   // realized results
	real     int64   // their sum (lamports)
	hasSp    bool    // a record with sp: the bill is the arm x profile's own (a plain base row has no try records read)
	reactive bool
}

type d63Send struct {
	rows      map[string]*d63Row
	winKey    map[int64]string // window -> its fill's key (the realized join)
	setupArm  map[int64]string // window -> its arm (presend_live_setup's kind; the setup's land record says "setup")
	reactMint map[string]string
	// the file
	fileN                      int64
	fileID, filePath, fileErr  string // fileErr: the newest event was a refusal
	names                      []string
	profDesc                   []string // per profile (the send_profiles record)
	loadsL, refL, loadsR, refR int64
	lastRefused                string
	// the status part
	hasStatus             bool
	stN                   int64
	stID, stRefused       string
	arms, held            string
	setups                [5]int64 // setups ok failed unseen lean
	setupFees, closeFees  int64
	hasSend63             bool
	endLean               *bool
	endAssign, endHeld    string
	events                []string // key refusals / HELD / file events, newest last (at most 8)
	recsSeen              bool
}

type d63PF1 struct {
	hasStatus                          bool
	mode                               string
	held                               bool
	creates, failedCr, scored, would   int64
	armsPaper, armsLive                int64
	winOpen, paperOpen, tries, dry     int64
	fills, late                        int64
	med                                string
	le10, le30, next, noSell           int64
	paperN, paperSold, paperFill10     int64
	paperSum                           [3]float64
	real                               int64
	rzN, closed, unsold                int64
	bFills, bFillsMax                  int64
	bReal, bLossCap, bRzN              int64
	feeDay, feeDayCap, fee, feeCap     int64
	latch                              string
	keys                               string
	tableAge                           string
	model                              string
	why, gates, notSent                string
	min0, minNow                       int
	would0                             int64
	tablePayers, tableCols, tableLast  int64
	tableID, tableBuilt                string
	modelID, modelName, modelLabel     string
	modelTau                           float64
	hasTau                             bool
	modelTrees, modelFeats             int64
	modelErr, tableErr, bindErr        string
	trips                              int64
	tripLine                           string
	events                             []string
	paperRecs                          int64
	paperSize                          float64
	rows                               map[string]*[5]float64 // paper row -> [windows, fills, x1.0, x0.8, x0.6] at pf1_size
	end                                map[string]any
	recsSeen                           bool
}

type d63Acc struct {
	send *d63Send
	pf   *d63PF1
	// PD7 variants' live exits from the DIP62K status part (dip63 keys)
	exitSt     [2]int64
	exitStSeen bool // a DIP62K part was read (its exits: the keys' or the fixed 1 / 2)
	exitKeyed  bool // a DIP62K part said "live exits ... (dip63 keys)"
}

func (D *D52Acc) d63a() *d63Acc {
	if D.d63 == nil {
		D.d63 = &d63Acc{}
	}
	return D.d63
}

func (A *d63Acc) sendS() *d63Send {
	if A.send == nil {
		A.send = &d63Send{rows: map[string]*d63Row{}, winKey: map[int64]string{}, setupArm: map[int64]string{}, reactMint: map[string]string{}}
	}
	return A.send
}

func (A *d63Acc) pfS() *d63PF1 {
	if A.pf == nil {
		A.pf = &d63PF1{rows: map[string]*[5]float64{}}
	}
	return A.pf
}

func (S *d63Send) row(k string) *d63Row {
	r := S.rows[k]
	if r == nil {
		if len(S.rows) >= 256 { // a garbage file must not grow the table without bound
			return &d63Row{}
		}
		r = &d63Row{}
		S.rows[k] = r
	}
	return r
}

func d63Event(ev *[]string, min int, s string) {
	*ev = append(*ev, "min "+Itoa(int64(min))+": "+RuneSlice(s, 300))
	if len(*ev) > 8 {
		*ev = (*ev)[len(*ev)-8:]
	}
}

// ---------------------------------------------------------------------------------------------------------- the text log

var (
	rxD63Setups = regexp.MustCompile(`\| SEND63 setups (\d+) ok (\d+) failed (\d+) unseen (\d+) lean (\d+) \| setup fees ([\d.]+) close fees ([\d.]+) SOL`)
	rxD63Exits  = regexp.MustCompile(`live exits pd7v6 (\d+) / pd7v4 (\d+) slots \(dip63 keys\)`)
	rxD63Prof   = regexp.MustCompile(`^profiles (\d+) id ([0-9a-f]+)(?: \(last file REFUSED: (.*)\))?$`)
	rxD63Load   = regexp.MustCompile(`^SEND PROFILES loaded: (\d+) profiles \[(.*)\] id ([0-9a-f]+) \((.*)\)$`)
	rxD63PF1    = regexp.MustCompile(`^PF1 status: mode (\w+)( \(live HELD\))? \| creates (\d+) \(failed (\d+)\) scored (\d+) would-arm (\d+) arms paper (\d+) live (\d+) \| windows open (\d+) paper open (\d+) \| tries (\d+) dry (\d+) \| fills (\d+) \(late (\d+)\) landing tx_behind median (\S+) <=10 (\d+)% <=30 (\d+)% next-slot (\d+) no-sell (\d+) \| paper rows (\d+) \(sold (\d+), row 10 fills (\d+) sum x1\.0/x0\.8/x0\.6 ([-+][\d.]+)/([-+][\d.]+)/([-+][\d.]+) SOL\) \| real P&L ([-+][\d.]+) SOL \((\d+) results\) closed (\d+) unsold (\d+) \| budgets fills (\d+)/(\d+) realized ([-+][\d.]+) \(cap -([\d.]+), (\d+) results\) fees today ([\d.]+)/([\d.]+) fees ([\d.]+)/([\d.]+) SOL(?: BUDGET REACHED: (\w+))? \| keys (size [^|]*?) \| payer table age (none|\d+ s \(last_slot \d+\)) \| model (none|\S+ \([^)]*\))(?: \| why \{([^}]*)\})?(?: \| gates \{([^}]*)\})?(?: \| not sent (.*))?$`)
	rxD63Meta   = regexp.MustCompile(`^PF1 (MODEL|PAYER TABLE) loaded( again)?: (.*) \((\{.*\})\)$`)
)

// d63Status: the DIP status line's dip63 parts (the send part, the lean setups, DIP62K's live exits).
func (D *D52Acc) d63Status(st string) {
	if D == nil {
		return
	}
	if i := strings.Index(st, "| SEND dip63: "); i >= 0 {
		D.d63a().sendS().statusPart(st[i+len("| SEND dip63: "):])
	}
	if strings.Contains(st, "| SEND63 setups ") {
		if m := rxD63Setups.FindStringSubmatch(st); m != nil {
			S := D.d63a().sendS()
			S.hasSend63 = true
			for i := 0; i < 5; i++ {
				S.setups[i] = atoi(m[1+i])
			}
			S.setupFees, S.closeFees = mustLam(m[6]), mustLam(m[7])
		}
	}
	if strings.Contains(st, "| DIP62K list ") {
		m := rxD63Exits.FindStringSubmatch(st)
		if m == nil && D.d63 == nil {
			return // the fixed exits and no key ever: nothing of dip63
		}
		A := D.d63a()
		A.exitStSeen = true
		A.exitSt = [2]int64{1, 2}
		if m != nil {
			A.exitKeyed = true
			A.exitSt = [2]int64{atoi(m[1]), atoi(m[2])}
		}
	}
}

// statusPart: "profiles N id X[ (last file REFUSED: e)] | arms ...[ | HELD a, b][ | tries/rate_skip/landed/fills k a/b/c/d[ setups n], ...]"
func (S *d63Send) statusPart(rest string) {
	i := strings.Index(rest, " | arms ")
	if i < 0 {
		return
	}
	m := rxD63Prof.FindStringSubmatch(rest[:i])
	if m == nil {
		return
	}
	S.hasStatus = true
	S.stN, S.stID, S.stRefused = atoi(m[1]), m[2], m[3]
	S.held = ""
	for j, seg := range strings.Split(rest[i+3:], " | ") {
		seg = strings.TrimSuffix(seg, " (not wired: dip63 part 1)")
		switch {
		case j == 0 && strings.HasPrefix(seg, "arms "):
			S.arms = strings.TrimPrefix(seg, "arms ")
		case strings.HasPrefix(seg, "HELD "):
			S.held = strings.TrimPrefix(seg, "HELD ")
		case strings.HasPrefix(seg, "tries/rate_skip/landed/fills "):
			for _, e := range strings.Split(strings.TrimPrefix(seg, "tries/rate_skip/landed/fills "), ", ") {
				S.count(e)
			}
		default:
			return
		}
	}
}

// count: one "key a/b/c/d[ setups n]" of the engine's counters.
func (S *d63Send) count(e string) {
	f := strings.Fields(e)
	if len(f) < 2 {
		return
	}
	n := strings.Split(f[1], "/")
	if len(n) != 4 {
		return
	}
	r := S.row(f[0])
	r.hasCnt = true
	for i := 0; i < 4; i++ {
		r.cnt[i] = atoi(n[i])
	}
	r.cnt[4] = 0
	if len(f) >= 4 && f[2] == "setups" {
		r.cnt[4] = atoi(f[3])
	}
	if a, _, _ := strings.Cut(f[0], "/"); a == "regular" || a == "lr1" {
		r.reactive = true
	}
}

// d63Line: the dip63 lines (true: consumed).
func (D *D52Acc) d63Line(st string, min int) bool {
	if D == nil || len(st) < 4 {
		return false
	}
	switch {
	case strings.HasPrefix(st, "PF1 status: "):
		D.d63a().pfS().status(st, min)
		return true
	case strings.HasPrefix(st, "PRESEND LIVE LEDGER MODES dip63: "):
		rest := strings.TrimPrefix(st, "PRESEND LIVE LEDGER MODES dip63: ")
		k := strings.TrimLeft(rest, `"`)
		if j := strings.IndexAny(k, `" `); j >= 0 {
			k = k[:j]
		}
		A := D.d63a()
		switch {
		case strings.HasPrefix(k, "pf1"):
			d63Event(&A.pfS().events, min, rest)
		case strings.HasPrefix(k, "send_"):
			d63Event(&A.sendS().events, min, rest)
		}
		return true
	case strings.HasPrefix(st, "PF1 BUDGET REACHED"):
		p := D.d63a().pfS()
		p.trips++
		p.tripLine = st
		d63Event(&p.events, min, st)
		return true
	case strings.HasPrefix(st, "PF1 MODEL ") || strings.HasPrefix(st, "PF1 PAYER TABLE ") || strings.HasPrefix(st, "PF1 FILES DO NOT FIT"):
		p := D.d63a().pfS()
		if m := rxD63Meta.FindStringSubmatch(st); m != nil {
			var o map[string]any
			if json.Unmarshal([]byte(m[4]), &o) == nil {
				p.meta(m[1] == "MODEL", o)
			}
			if m[1] == "MODEL" {
				p.modelErr = ""
			} else {
				p.tableErr = ""
			}
		} else if strings.HasPrefix(st, "PF1 MODEL NOT loaded") {
			p.modelErr = st
		} else if strings.HasPrefix(st, "PF1 PAYER TABLE NOT loaded") {
			p.tableErr = st
		} else if strings.HasPrefix(st, "PF1 FILES DO NOT FIT") {
			p.bindErr = st
		}
		d63Event(&p.events, min, st)
		return true
	case strings.HasPrefix(st, "SEND PROFILES loaded: "):
		S := D.d63a().sendS()
		S.loadsL++
		if m := rxD63Load.FindStringSubmatch(st); m != nil {
			S.fileN, S.fileID, S.filePath = atoi(m[1]), m[3], m[4]
			S.names = nil
			if m[2] != "" {
				S.names = strings.Split(m[2], ", ")
			}
		}
		S.fileErr = ""
		d63Event(&S.events, min, st)
		return true
	case strings.HasPrefix(st, "SEND PROFILES REFUSED"):
		S := D.d63a().sendS()
		S.refL++
		why := strings.TrimSuffix(strings.TrimPrefix(st, "SEND PROFILES REFUSED ("), "): the old profiles stay")
		S.fileErr, S.lastRefused = why, why
		d63Event(&S.events, min, st)
		return true
	case strings.HasPrefix(st, "=== DIP | SEND dip63: "):
		D.d63a().sendS().statusPart(strings.TrimPrefix(st, "=== DIP | SEND dip63: "))
		return true
	}
	return false
}

// status: the "PF1 status:" line.
func (p *d63PF1) status(st string, min int) {
	m := rxD63PF1.FindStringSubmatch(st)
	if m == nil {
		return
	}
	if !p.hasStatus {
		p.min0, p.would0 = min, atoi(m[6])
	}
	p.hasStatus = true
	p.minNow = min
	p.mode, p.held = m[1], m[2] != ""
	p.creates, p.failedCr, p.scored, p.would, p.armsPaper, p.armsLive = atoi(m[3]), atoi(m[4]), atoi(m[5]), atoi(m[6]), atoi(m[7]), atoi(m[8])
	p.winOpen, p.paperOpen, p.tries, p.dry = atoi(m[9]), atoi(m[10]), atoi(m[11]), atoi(m[12])
	p.fills, p.late, p.med, p.le10, p.le30, p.next, p.noSell = atoi(m[13]), atoi(m[14]), m[15], atoi(m[16]), atoi(m[17]), atoi(m[18]), atoi(m[19])
	p.paperN, p.paperSold, p.paperFill10 = atoi(m[20]), atoi(m[21]), atoi(m[22])
	for i := 0; i < 3; i++ {
		p.paperSum[i], _ = strconv.ParseFloat(m[23+i], 64)
	}
	p.real, p.rzN, p.closed, p.unsold = mustLam(m[26]), atoi(m[27]), atoi(m[28]), atoi(m[29])
	p.bFills, p.bFillsMax, p.bReal, p.bLossCap, p.bRzN = atoi(m[30]), atoi(m[31]), mustLam(m[32]), mustLam(m[33]), atoi(m[34])
	p.feeDay, p.feeDayCap, p.fee, p.feeCap = mustLam(m[35]), mustLam(m[36]), mustLam(m[37]), mustLam(m[38])
	p.latch, p.keys, p.tableAge, p.model = m[39], m[40], m[41], m[42]
	p.why, p.gates, p.notSent = m[43], m[44], m[45]
}

// meta: a file's meta (the load line's JSON or the pf1_files record's "meta").
func (p *d63PF1) meta(model bool, o map[string]any) {
	str := func(k string) string { s, _ := o[k].(string); return s }
	num := func(k string) int64 { x, _ := numOf(o[k]); return int64(x) }
	if model {
		p.modelID, p.modelName, p.modelLabel = str("id"), str("name"), str("label")
		if t, ok := numOf(o["tau"]); ok {
			p.modelTau, p.hasTau = t, true
		}
		p.modelTrees, p.modelFeats = num("trees"), num("features")
		return
	}
	p.tableID, p.tableBuilt = str("id"), str("built_utc")
	p.tablePayers, p.tableCols, p.tableLast = num("payers"), num("columns"), num("last_slot")
}

// ---------------------------------------------------------------------------------------------------------- the records

var (
	d63Sp = []byte(`"sp":"`)
	d63Tb = []byte(`"tx_behind"`)
)

type d63Rec struct {
	W        *float64 `json:"w"`
	Kind     string   `json:"kind"`
	Sp       *string  `json:"sp"`
	SpCell   *float64 `json:"sp_cell"`
	Res      string   `json:"res"`
	Fee      float64  `json:"fee"`
	Setup    bool     `json:"setup"`
	TxBehind json.RawMessage `json:"tx_behind"` // absent (nil) / null (next slot or no trigger) / a number
	Trig     *struct {
		Slot float64 `json:"slot"`
	} `json:"trig"`
	Pnl  *float64 `json:"pnl"`
	Mint string   `json:"mint"`
}

// d63Feed: the dip63 records (true: consumed; the generic ones are looked at, never consumed).
func (D *D52Acc) d63Feed(ev, line []byte) bool {
	switch string(ev) {
	case "send_profiles":
		D.d63SendFile(line)
		return true
	case "pf1_files", "pf1_budget", "pf1_paper":
		D.d63PF1Rec(string(ev), line)
		return true
	case "pf1_decision", "pf1_arm", "pf1_window_end":
		D.d63a().pfS().recsSeen = true
		if string(ev) == "pf1_window_end" { // dip68's honest-landing fields, when there (d68.go)
			D.d68Window(line)
		}
		return true
	case "presend_attempt_land", "presend_live_fill", "presend_live_realized", "presend_live_setup", "fire":
	default:
		return false
	}
	ps := bytes.Contains(line, d63Sp)
	switch string(ev) {
	case "presend_attempt_land":
		if !ps {
			return false
		}
	case "presend_live_fill":
		if !ps && !bytes.Contains(line, d63Tb) {
			return false
		}
	case "presend_live_realized":
		if D.d63 == nil || D.d63.send == nil || (len(D.d63.send.winKey) == 0 && !ps) {
			return false
		}
	case "presend_live_setup", "fire":
		if !ps {
			return false
		}
	}
	var r d63Rec
	if !decodeLoose(line, &r) {
		return false
	}
	// the substrings can sit in a nested object (dip62q's HM1 fill part has its own "tx_behind"): the top-level fields decide
	switch string(ev) {
	case "presend_live_fill":
		if r.Sp == nil && r.TxBehind == nil {
			return false
		}
	case "presend_live_realized":
		if _, ok := D.d63.send.winKey[int64(numOr(r.W, -1))]; !ok && r.Sp == nil {
			return false
		}
	default:
		if r.Sp == nil {
			return false
		}
	}
	S := D.d63a().sendS()
	S.recsSeen = true
	sp, cell := "", r.SpCell
	if r.Sp != nil {
		sp = *r.Sp
	}
	w := int64(-1)
	if r.W != nil {
		w = int64(*r.W)
	}
	switch string(ev) {
	case "presend_live_setup":
		if w >= 0 && len(S.setupArm) < 65536 {
			S.setupArm[w] = d63Arm(r.Kind)
		}
	case "fire":
		arm := "regular"
		if strings.HasPrefix(r.Kind, "lr1") {
			arm = "lr1"
		}
		k := d63Key(arm, sp, cell)
		S.row(k).reactive, S.row(k).hasSp = true, true
		if r.Mint != "" && len(S.reactMint) < 65536 {
			S.reactMint[r.Mint] = k
		}
	case "presend_attempt_land":
		arm := d63Arm(r.Kind)
		if r.Kind == "setup" || r.Setup {
			arm = S.setupArm[w]
			if arm == "" {
				arm = "?"
			}
			x := S.row(d63Key(arm, sp, cell))
			x.hasSp = true
			x.setupN++
			x.bill += int64(r.Fee)
			return false
		}
		x := S.row(d63Key(arm, sp, cell))
		x.hasSp = true
		if r.Res != "ok" && r.Fee > 0 {
			x.failN++
			x.bill += int64(r.Fee)
		}
	case "presend_live_fill":
		if sp == "" {
			sp = "base"
		}
		k := d63Key(d63Arm(r.Kind), sp, cell)
		x := S.row(k)
		x.hasSp = x.hasSp || r.Sp != nil
		x.fills++
		var tb float64
		switch {
		case len(r.TxBehind) > 0 && string(r.TxBehind) != "null" && json.Unmarshal(r.TxBehind, &tb) == nil:
			if len(x.tb) < 100000 {
				x.tb = append(x.tb, int64(tb))
			}
		case r.Trig != nil:
			x.next++
		default:
			x.noTrig++
		}
		if w >= 0 && len(S.winKey) < 65536 {
			S.winKey[w] = k
		}
	case "presend_live_realized":
		k, ok := S.winKey[w]
		if !ok {
			k = d63Key(d63Arm(r.Kind), sp, cell)
		}
		if r.Pnl != nil {
			x := S.row(k)
			x.rzN++
			x.real += int64(*r.Pnl)
		}
	}
	return false
}

// d63SendFile: send_profiles {ok, id, names, path, profiles} / {ok: false, err, path, kept}.
func (D *D52Acc) d63SendFile(line []byte) {
	var o struct {
		Ok       bool                       `json:"ok"`
		ID       string                     `json:"id"`
		Names    []string                   `json:"names"`
		Path     string                     `json:"path"`
		Err      string                     `json:"err"`
		Profiles map[string]json.RawMessage `json:"profiles"`
	}
	if !decodeLoose(line, &o) {
		D.bad++
		return
	}
	S := D.d63a().sendS()
	S.recsSeen = true
	if !o.Ok {
		S.refR++
		S.fileErr, S.lastRefused = o.Err, o.Err
		return
	}
	S.loadsR++
	S.fileErr = ""
	S.fileID, S.filePath, S.names, S.fileN = o.ID, o.Path, o.Names, int64(len(o.Names))
	S.profDesc = S.profDesc[:0]
	for _, n := range o.Names {
		if raw, ok := o.Profiles[n]; ok {
			S.profDesc = append(S.profDesc, n+": "+d63ProfDesc(raw))
		}
	}
}

// d63ProfDesc: one profile in a few words ("v3, k 36 = 3 x 12, CU 90,000 x ladder 10,000..600,000 (12 log), lanes a:2 b:1 (tip 2,000,000)").
func d63ProfDesc(raw json.RawMessage) string {
	var p struct {
		Use     string `json:"use"`
		Shape   string `json:"shape"`
		CuLimit int64  `json:"cu_limit"`
		CuPrice struct {
			Fixed  *int64 `json:"fixed"`
			Ladder *struct {
				Min, Max, Levels int64
				Dist             string
			} `json:"ladder"`
		} `json:"cu_price"`
		Intents, Copies, K, Front int64
		Lanes                     []struct {
			Lane string `json:"lane"`
			W    int64  `json:"w"`
			Tip  *int64 `json:"tip"`
		} `json:"lanes"`
		Deadline int64 `json:"deadline_slots"`
		MaxPS    int64 `json:"max_per_sec"`
	}
	if json.Unmarshal(raw, &p) != nil {
		return "?"
	}
	s := p.Shape
	if p.Use == "reactive" {
		s = "reactive"
	}
	s += ", k " + Itoa(p.K) + " = " + Itoa(p.Intents) + " x " + Itoa(p.Copies)
	if p.Front > 0 {
		s += " (+" + Itoa(p.Front) + " first slot)"
	}
	s += ", CU " + IC(p.CuLimit) + " x "
	switch {
	case p.CuPrice.Fixed != nil:
		s += IC(*p.CuPrice.Fixed)
	case p.CuPrice.Ladder != nil:
		l := p.CuPrice.Ladder
		s += "ladder " + IC(l.Min) + ".." + IC(l.Max) + " (" + Itoa(l.Levels) + " " + l.Dist + ")"
	}
	var ls []string
	for _, l := range p.Lanes {
		x := l.Lane + ":" + Itoa(l.W)
		if l.Tip != nil {
			x += " (tip " + IC(*l.Tip) + ")"
		}
		ls = append(ls, x)
	}
	s += ", lanes " + strings.Join(ls, " ") + ", deadline +" + Itoa(p.Deadline) + ", " + Itoa(p.MaxPS) + "/s"
	return s
}

// d63PF1Rec: pf1_files / pf1_budget / pf1_paper.
func (D *D52Acc) d63PF1Rec(ev string, line []byte) {
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return
	}
	p := D.d63a().pfS()
	p.recsSeen = true
	s := func(k string) string { x, _ := o[k].(string); return x }
	switch ev {
	case "pf1_files":
		ok, _ := o["ok"].(bool)
		switch s("which") {
		case "model":
			if ok {
				p.meta(true, mapOf(o["meta"]))
				p.modelErr = ""
			} else {
				p.modelErr = "PF1 MODEL NOT loaded (" + s("err") + ")"
			}
		case "payers":
			if ok {
				p.meta(false, mapOf(o["meta"]))
				p.tableErr = ""
			} else {
				p.tableErr = "PF1 PAYER TABLE NOT loaded (" + s("err") + ")"
			}
		case "bind":
			if ok {
				p.bindErr = ""
			} else {
				p.bindErr = "PF1 FILES DO NOT FIT: " + s("err")
			}
		}
	case "pf1_budget":
		if p.tripLine == "" || !strings.Contains(p.tripLine, s("budget")) {
			p.tripLine = "PF1 BUDGET REACHED (" + s("budget") + ": " + s("what") + ")"
		}
	case "pf1_paper":
		p.paperRecs++
		sz, _ := o["sizes"].([]any)
		if len(sz) > 0 {
			p.paperSize, _ = numOf(sz[0])
		}
		if p.paperSize <= 0 {
			return
		}
		for k, v := range mapOf(o["fills"]) {
			row, size, ok := strings.Cut(k, "|")
			f, err := strconv.ParseFloat(size, 64)
			if !ok || err != nil || f-p.paperSize > 1e-9 || p.paperSize-f > 1e-9 {
				continue
			}
			a := p.rows[row]
			if a == nil {
				if len(p.rows) >= 16 {
					continue
				}
				a = &[5]float64{}
				p.rows[row] = a
			}
			a[0]++
			c := mapOf(v)
			if fill, _ := c["fill"].(bool); !fill {
				continue
			}
			a[1]++
			pn, _ := c["pnl"].([]any)
			for i := 0; i < 3 && i < len(pn); i++ {
				x, _ := numOf(pn[i])
				a[2+i] += x
			}
		}
	}
}

// d63End: run_end.send_profiles / run_end.pf1.
func (D *D52Acc) d63End(o map[string]any) {
	if sp := mapOf(o["send_profiles"]); sp != nil {
		S := D.d63a().sendS()
		for k, v := range mapOf(sp["counts"]) {
			c := mapOf(v)
			r := S.row(k)
			r.hasCnt = true
			for i, n := range []string{"tries", "rate_skip", "landed", "fills", "setups"} {
				x, _ := numOf(c[n])
				r.cnt[i] = int64(x)
			}
			if a, _, _ := strings.Cut(k, "/"); a == "regular" || a == "lr1" {
				r.reactive = true
			}
		}
		if b, ok := sp["lean_ok"].(bool); ok {
			S.endLean = &b
		}
		var as []string
		for _, a := range d63Arms {
			switch x := mapOf(sp["assign"])[a].(type) {
			case string:
				if x != "base" {
					as = append(as, a+" "+x)
				}
			case map[string]any:
				var ns []string
				ab, _ := x["ab"].([]any)
				for _, n := range ab {
					s, _ := n.(string)
					ns = append(ns, s)
				}
				as = append(as, a+" A/B ["+strings.Join(ns, ", ")+"]")
			}
		}
		S.endAssign = strings.Join(as, ", ")
		var hs []string
		hl, _ := sp["held"].([]any)
		for _, h := range hl {
			s, _ := h.(string)
			hs = append(hs, s)
		}
		S.endHeld = strings.Join(hs, ", ")
		if id, ok := sp["id"].(string); ok && S.fileID == "" {
			S.fileID = id
		}
	}
	if pf := mapOf(o["pf1"]); pf != nil {
		D.d63a().pfS().end = pf
	}
}

// ---------------------------------------------------------------------------------------------------------- the blocks

func numOr(p *float64, def float64) float64 {
	if p == nil {
		return def
	}
	return *p
}

func d63Med(v []int64) (int64, bool) {
	if len(v) == 0 {
		return 0, false
	}
	s := append([]int64(nil), v...)
	sort.Slice(s, func(i, j int) bool { return s[i] < s[j] })
	return s[len(s)/2], true
}

func d63Share(v []int64, max int64, den int64) string {
	if den <= 0 {
		return G.Dash
	}
	n := 0
	for _, x := range v {
		if x <= max {
			n++
		}
	}
	return F(100*float64(n)/float64(den), 0) + "%"
}

func d63Cnt(r *d63Row, i int) string {
	if !r.hasCnt {
		return G.Dash
	}
	return IC(r.cnt[i])
}

// d63Ctl: a dip63 key's value (D.ctl from the ledger-mode records; "" = never set).
func (D *D52Acc) d63Ctl(k string) string {
	if c, ok := D.ctl[k]; ok && c.Src == "dip63" {
		return c.Val
	}
	return ""
}

// d63Reactive: the realized P&L of the trades of each reactive profile's fired mints (lamports, results).
func d63Reactive(M *Model, S *d63Send) map[string][2]int64 {
	out := map[string][2]int64{}
	if M == nil || len(S.reactMint) == 0 {
		return out
	}
	for _, tr := range M.Trades {
		if tr == nil || !tr.HasPnl || tr.Kind == "PS" {
			continue
		}
		if k, ok := S.reactMint[tr.Mint]; ok {
			x := out[k]
			x[0] += tr.Pnl
			x[1]++
			out[k] = x
		}
	}
	return out
}

// secSend63: the SEND PROFILES block (nil: no dip63 send line / record).
func (D *D52Acc) secSend63(M *Model) *D43Section {
	if D.d63 == nil || D.d63.send == nil {
		return nil
	}
	S := D.d63.send
	s := &D43Section{Key: "send63", Title: "SEND PROFILES (dip63: each arm's send recipe; counts = the engine's, landing / bill / realized from the records)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	// the file
	id := S.fileID
	if S.hasStatus && S.stID != "" {
		id = S.stID
	}
	if len(id) > 8 {
		id = id[:8]
	}
	n := S.fileN
	if S.hasStatus {
		n = S.stN
	}
	loads, refs := max(S.loadsL, S.loadsR), max(S.refL, S.refR)
	fl := "file: "
	if n == 0 && id == "" {
		fl += "none loaded"
	} else {
		fl += IC(n) + " profiles [" + strings.Join(S.names, ", ") + "] id " + orQ(id)
		if S.filePath != "" {
			fl += " (" + S.filePath + ")"
		}
	}
	fl += sep + "loads " + IC(loads) + sep + "refused " + IC(refs)
	if S.fileErr != "" || S.stRefused != "" {
		e := S.fileErr
		if S.stRefused != "" {
			e = S.stRefused
		}
		fl += " (NOW REFUSED: " + e + "; the old profiles stay)"
		s.Tones[len(s.Lines)] = "warn"
	} else if S.lastRefused != "" {
		fl += " (last refused: " + S.lastRefused + ")"
	}
	s.Lines = append(s.Lines, fl)
	for _, d := range S.profDesc {
		s.Lines = append(s.Lines, "  "+d)
	}
	J.Set("file", (&JObj{}).Set("profiles", n).Set("names", d63StrList(S.names)).Set("id", optStr(id)).Set("path", optStr(S.filePath)).Set("loads", loads).Set("refused", refs).
		Set("error", optStr(S.fileErr+S.stRefused)))
	// assignments, HELD, the lean interlock
	arms := S.arms
	if !S.hasStatus {
		arms = S.endAssign
		if arms == "" {
			arms = d63CtlAssign(D)
		}
	}
	if arms == "" {
		arms = "all base"
	}
	al := "assignments now: " + arms
	if arms != "all base" {
		al += sep + "every other arm base (its dip62s path)"
	}
	held := S.held
	if !S.hasStatus {
		held = S.endHeld
	}
	if held != "" {
		al += sep + "HELD " + held + " (present at the first read: base until the key reads \"base\", then is written again)"
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, al)
	lean := false
	switch v := D.d63Ctl("send_lean_ok"); {
	case v != "":
		lean = v == "true"
	case S.endLean != nil:
		lean = *S.endLean
	}
	if lean {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "send_lean_ok TRUE: lean profiles may be assigned (the lean shape's on-chain checks must have passed the lead's simulation)")
	} else {
		s.Lines = append(s.Lines, "send_lean_ok false: every lean profile is REFUSED for every arm (absent = false)")
	}
	J.Set("assign", arms).Set("held", optStr(held)).Set("lean_ok", lean)
	if S.hasSend63 {
		st := S.setups
		s.Lines = append(s.Lines, "lean setups "+IC(st[0])+" (ok "+IC(st[1])+", failed "+IC(st[2])+", unseen "+IC(st[3])+")"+sep+"windows turned lean "+IC(st[4])+
			sep+"setup fees "+F(float64(S.setupFees)/LAM, 6)+", close fees "+F(float64(S.closeFees)/LAM, 6)+" SOL")
		J.Set("setups", (&JObj{}).Set("sent", st[0]).Set("ok", st[1]).Set("failed", st[2]).Set("unseen", st[3]).Set("lean", st[4]).Set("setup_fees", S.setupFees).Set("close_fees", S.closeFees))
	}
	// the table
	keys := make([]string, 0, len(S.rows))
	for k := range S.rows {
		keys = append(keys, k)
	}
	sort.Slice(keys, func(i, j int) bool {
		ai, _, _ := strings.Cut(keys[i], "/")
		aj, _, _ := strings.Cut(keys[j], "/")
		if x, y := d63ArmIx(ai), d63ArmIx(aj); x != y {
			return x < y
		}
		return keys[i] < keys[j]
	})
	react := d63Reactive(M, S)
	if len(keys) > 0 {
		hdr := PadRight("arm/profile[#cell]", 22) + PadLeft("tries", 8) + PadLeft("rate_skip", 10) + PadLeft("landed", 8) + PadLeft("fills", 7) + PadLeft("tx p50", 8) +
			PadLeft("<=10", 6) + PadLeft("<=30", 6) + PadLeft("next", 6) + PadLeft("bill", 10) + PadLeft("realized", 10) + PadLeft("net", 10)
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, hdr)
		rj := &JObj{}
		for _, k := range keys {
			r := S.rows[k]
			den := int64(len(r.tb)) + r.next
			med := G.Dash
			if m, ok := d63Med(r.tb); ok {
				med = Itoa(m)
			}
			fills := r.fills
			if r.hasCnt && r.cnt[3] > fills {
				fills = r.cnt[3]
			}
			bill, real, rzN, net := G.Dash, G.Dash, r.rzN, G.Dash
			billL, realL := r.bill, r.real
			if r.reactive {
				x := react[k]
				realL, rzN = x[0], x[1]
				if rzN > 0 {
					real = FS(float64(realL)/LAM, 4)
					net = real // the trades' P&L (a failed buy's booked P&L included)
				}
			} else {
				if r.hasSp {
					bill = F(float64(billL)/LAM, 4)
				}
				if rzN > 0 {
					real = FS(float64(realL)/LAM, 4)
				}
				if r.hasSp && (rzN > 0 || billL > 0) {
					net = FS(float64(realL-billL)/LAM, 4)
				}
			}
			next := G.Dash
			if den > 0 {
				next = F(100*float64(r.next)/float64(den), 0) + "%"
			}
			l := PadRight(k, 22) + PadLeft(d63Cnt(r, 0), 8) + PadLeft(d63Cnt(r, 1), 10) + PadLeft(d63Cnt(r, 2), 8) + PadLeft(IC(fills), 7) + PadLeft(med, 8) +
				PadLeft(d63Share(r.tb, 10, den), 6) + PadLeft(d63Share(r.tb, 30, den), 6) + PadLeft(next, 6) + PadLeft(bill, 10) + PadLeft(real, 10) + PadLeft(net, 10)
			if r.hasCnt && r.cnt[4] > 0 {
				l += "  setups " + IC(r.cnt[4])
			}
			if r.reactive {
				l += "  (reactive)"
			}
			if r.hasSp && !r.reactive && rzN > 0 {
				if realL-billL < 0 {
					s.Tones[len(s.Lines)] = "neg"
				} else {
					s.Tones[len(s.Lines)] = "pos"
				}
			}
			s.Pre = append(s.Pre, len(s.Lines))
			s.Lines = append(s.Lines, l)
			x := (&JObj{}).Set("fills", fills).Set("fill_records", r.fills).Set("tx_behind_in_slot", int64(len(r.tb))).Set("next_slot", r.next).Set("no_trigger", r.noTrig).
				Set("failed", r.failN).Set("bill_lamports", billL).Set("setups_land", r.setupN).Set("realized_lamports", realL).Set("realized_n", rzN).Set("reactive", r.reactive)
			if r.hasCnt {
				x.Set("tries", r.cnt[0]).Set("rate_skip", r.cnt[1]).Set("landed", r.cnt[2]).Set("engine_fills", r.cnt[3]).Set("setups", r.cnt[4])
			}
			if m, ok := d63Med(r.tb); ok {
				x.Set("tx_behind_p50", m)
			}
			rj.Set(k, x)
		}
		J.Set("rows", rj)
		s.Lines = append(s.Lines, "  tx = transactions between the trigger and our fill in its slot (the window's own trigger, else the crossing trade); <=10 / <=30 / next = shares of the fills with a trigger;"+
			" bill = failed tries' fees + lean setups (SOL); net = realized - bill; a plain base row (no A/B cell) has no try records read: bill / net -")
	}
	if len(S.events) > 0 {
		for _, e := range S.events {
			s.Lines = append(s.Lines, "  "+e)
		}
		J.Set("events", d63StrList(S.events))
	}
	return s
}

func d63StrList(v []string) []any {
	out := make([]any, len(v))
	for i, x := range v {
		out[i] = x
	}
	return out
}

// d63CtlAssign: the send_<arm> / send_<arm>_ab keys in force from the ledger-mode records (when no status part said it).
func d63CtlAssign(D *D52Acc) string {
	var as []string
	for _, a := range d63Arms {
		if v := D.d63Ctl("send_" + a + "_ab"); v != "" && v != "null" && v != G.Dash && v != "[]" {
			as = append(as, a+" A/B "+v)
		} else if v := strings.Trim(D.d63Ctl("send_"+a), `"`); v != "" && v != "base" && v != G.Dash {
			as = append(as, a+" "+v)
		}
	}
	return strings.Join(as, ", ")
}

// secPF163: the PF1 block (nil: no PF1 line / record).
func (D *D52Acc) secPF163() *D43Section {
	if D.d63 == nil || D.d63.pf == nil {
		return nil
	}
	p := D.d63.pf
	s := &D43Section{Key: "pf1", Title: "PF1 (dip63: payer first-dump arm; paper rows never part of the run total; live fills = the PF1 row of P&L BY ARM KIND)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	if !p.hasStatus {
		d63PF1End(p)
	}
	mode := strings.ToUpper(orQ(p.mode))
	head := "mode " + mode
	if p.held {
		head += " (live HELD: write \"log\" or \"paper\", then \"live\")"
		s.Tones[len(s.Lines)] = "warn"
	}
	modelID, modelName := p.modelID, p.modelName
	if m := p.model; m != "" && m != "none" {
		a, b, _ := strings.Cut(m, " (")
		modelID, modelName = a, strings.TrimSuffix(b, ")")
	}
	if p.model == "none" {
		head += sep + "model NONE"
		s.Tones[len(s.Lines)] = "warn"
	} else {
		head += sep + "model " + orQ(modelID) + " (" + modelName
		if p.modelLabel != "" {
			head += ", " + p.modelLabel
		}
		head += ")"
	}
	tau := ""
	if i := strings.Index(p.keys, " tau "); i >= 0 {
		tau = strings.Fields(p.keys[i+5:])[0]
		if strings.Contains(p.keys[i:], "tau "+tau+" (key)") {
			tau += " (key)"
		}
	}
	if (tau == "" || tau == "-") && p.hasTau {
		tau = F(p.modelTau, 5)
	}
	head += " tau " + orQ(tau)
	if p.modelTrees > 0 {
		head += " [" + IC(p.modelTrees) + " trees, " + IC(p.modelFeats) + " inputs]"
	}
	tl := "payer table "
	if p.tablePayers > 0 {
		tl += IC(p.tablePayers) + " payers, " + IC(p.tableCols) + " columns, "
	}
	switch p.tableAge {
	case "":
		tl += "age ?"
	case "none":
		tl += "NONE loaded"
		s.Tones[len(s.Lines)] = "warn"
	default:
		tl += "age " + p.tableAge
		if f := strings.Fields(p.tableAge); len(f) > 0 {
			if a := atoi(f[0]); a > 600 {
				tl += " STALE (no arm past pf1_payers_max_age_s)"
				s.Tones[len(s.Lines)] = "warn"
			}
		}
	}
	head += sep + tl
	s.Lines = append(s.Lines, head)
	for _, e := range []string{p.modelErr, p.tableErr, p.bindErr} {
		if e != "" {
			s.Tones[len(s.Lines)] = "warn"
			s.Lines = append(s.Lines, "  "+e)
		}
	}
	rate := perDay(p.would, int(p.would0), p.minNow, p.min0)
	s.Lines = append(s.Lines, "creates "+IC(p.creates)+" (failed "+IC(p.failedCr)+")"+sep+"scored "+IC(p.scored)+sep+"would-arm "+IC(p.would)+" (~"+rate+"/day)"+
		sep+"arms paper "+IC(p.armsPaper)+", live "+IC(p.armsLive))
	s.Lines = append(s.Lines, "windows open "+IC(p.winOpen)+" (paper "+IC(p.paperOpen)+")"+sep+"tries "+IC(p.tries)+" (dry "+IC(p.dry)+")"+sep+"fills "+IC(p.fills)+" (late "+IC(p.late)+")")
	s.Lines = append(s.Lines, "landing (tx behind the creator's first sell): median "+p.med+sep+"<=10 "+Itoa(p.le10)+"%"+sep+"<=30 "+Itoa(p.le30)+"%"+sep+"next slot "+IC(p.next)+
		sep+"fills with no sell "+IC(p.noSell))
	s.Lines = append(s.Lines, "paper windows "+IC(p.paperN)+" (sold "+IC(p.paperSold)+")"+sep+"row 10 fills "+IC(p.paperFill10)+", sum x1.0 "+FS(p.paperSum[0], 4)+
		" / x0.8 "+FS(p.paperSum[1], 4)+" / x0.6 "+FS(p.paperSum[2], 4)+" SOL (PAPER)")
	if len(p.rows) > 0 {
		l := "  paper by row at " + F(p.paperSize, 3) + " SOL (fills/windows, x1.0 / x0.8 / x0.6):"
		for _, r := range d63PaperRows(p.rows) {
			a := p.rows[r]
			l += " " + r + " " + icf(a[1]) + "/" + icf(a[0]) + " " + FS(a[2], 4) + "/" + FS(a[3], 4) + "/" + FS(a[4], 4) + ";"
		}
		s.Lines = append(s.Lines, strings.TrimSuffix(l, ";"))
	}
	rl := "real P&L " + FS(float64(p.real)/LAM, 4) + " SOL (" + IC(p.rzN) + " results)" + sep + "closed " + IC(p.closed) + sep + "unsold " + IC(p.unsold)
	if p.unsold > 0 {
		s.Tones[len(s.Lines)] = "warn"
	} else if p.rzN > 0 {
		s.Tones[len(s.Lines)] = map[bool]string{true: "pos", false: "neg"}[p.real >= 0]
	}
	s.Lines = append(s.Lines, rl)
	bl := "budgets: fills " + IC(p.bFills) + "/" + IC(p.bFillsMax) + sep + "realized " + FS(float64(p.bReal)/LAM, 4) + " (cap -" + F(float64(p.bLossCap)/LAM, 4) + ")" +
		sep + "fees today " + F(float64(p.feeDay)/LAM, 4) + "/" + F(float64(p.feeDayCap)/LAM, 4) + sep + "fees " + F(float64(p.fee)/LAM, 4) + "/" + F(float64(p.feeCap)/LAM, 4) + " SOL"
	if p.latch != "" {
		bl += sep + "BUDGET REACHED: " + p.latch + " (back to LOG by itself; raise it, write \"pf1\": \"log\", then \"live\")"
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, bl)
	if p.keys != "" {
		s.Lines = append(s.Lines, "keys: "+p.keys)
	}
	var sk []string
	if p.why != "" {
		sk = append(sk, "skips {"+p.why+"}")
	}
	if p.gates != "" {
		sk = append(sk, "gates {"+p.gates+"}")
	}
	if p.notSent != "" {
		sk = append(sk, "not sent "+p.notSent)
	}
	if len(sk) > 0 {
		s.Lines = append(s.Lines, strings.Join(sk, sep))
	}
	last := p.tripLine
	if len(p.events) > 0 {
		for _, e := range p.events {
			s.Lines = append(s.Lines, "  "+e)
		}
	} else if last != "" {
		s.Lines = append(s.Lines, "  "+last)
	}
	J.Set("mode", optStr(p.mode)).Set("held", p.held).Set("model", optStr(modelID)).Set("model_name", optStr(modelName)).Set("tau", optStr(tau)).
		Set("payers", p.tablePayers).Set("table_age", optStr(p.tableAge)).Set("creates", p.creates).Set("scored", p.scored).Set("would_arm", p.would).Set("would_arm_per_day", rate).
		Set("arms_paper", p.armsPaper).Set("arms_live", p.armsLive).Set("windows_open", p.winOpen).Set("tries", p.tries).Set("fills", p.fills).Set("tx_behind_p50", p.med).
		Set("le10_pct", p.le10).Set("le30_pct", p.le30).Set("next_slot", p.next).Set("paper_windows", p.paperN).Set("paper_row10_fills", p.paperFill10).
		Set("paper_row10_sum", []any{PyFloat(p.paperSum[0]), PyFloat(p.paperSum[1]), PyFloat(p.paperSum[2])}).Set("realized_lamports", p.real).Set("realized_n", p.rzN).
		Set("budget_fills", []any{p.bFills, p.bFillsMax}).Set("budget_fees_today", []any{p.feeDay, p.feeDayCap}).Set("budget_fees", []any{p.fee, p.feeCap}).
		Set("loss_cap_lamports", p.bLossCap).Set("latch", optStr(p.latch)).Set("keys", optStr(p.keys)).Set("trips", p.trips).Set("last_trip", optStr(last)).Set("events", d63StrList(p.events))
	return s
}

func d63PaperRows(m map[string]*[5]float64) []string {
	ks := make([]string, 0, len(m))
	for k := range m {
		ks = append(ks, k)
	}
	sort.Slice(ks, func(i, j int) bool {
		a, ea := strconv.Atoi(ks[i])
		b, eb := strconv.Atoi(ks[j])
		switch {
		case ea == nil && eb == nil:
			return a < b
		case ea == nil:
			return true
		case eb == nil:
			return false
		}
		return ks[i] < ks[j]
	})
	return ks
}

// d63PF1End: no status line read (the JSONL alone): run_end.pf1's counts.
func d63PF1End(p *d63PF1) {
	e := p.end
	if e == nil {
		return
	}
	n := func(m map[string]any, k string) int64 { x, _ := numOf(m[k]); return int64(x) }
	p.mode, _ = e["mode"].(string)
	p.held, _ = e["held"].(bool)
	c := mapOf(e["counts"])
	p.creates, p.failedCr, p.scored, p.would = n(c, "creates"), n(c, "failed_creates"), n(c, "scored"), n(c, "would_arm")
	p.armsPaper, p.armsLive, p.tries, p.dry, p.fills, p.late = n(c, "arms_paper"), n(c, "arms_live"), n(c, "tries"), n(c, "dry"), n(c, "fills"), n(c, "late_fills")
	p.next, p.noSell, p.closed, p.unsold, p.real, p.rzN = n(c, "next_slot"), n(c, "no_sell_fills"), n(c, "closed"), n(c, "unsold"), n(c, "realized"), n(c, "realized_n")
	var tb []int64
	tbl, _ := c["tx_behind"].([]any)
	for _, x := range tbl {
		f, _ := numOf(x)
		tb = append(tb, int64(f))
	}
	p.med = G.Dash
	if m, ok := d63Med(tb); ok {
		p.med = Itoa(m)
	}
	if den := int64(len(tb)) + p.next; den > 0 {
		for _, x := range tb {
			if x <= 10 {
				p.le10++
			}
			if x <= 30 {
				p.le30++
			}
		}
		p.le10, p.le30 = p.le10*100/den, p.le30*100/den
	}
	pp := mapOf(c["paper"])
	p.paperN, p.paperSold, p.paperFill10 = n(pp, "rows"), n(pp, "sold"), n(pp, "row10_fills")
	rs, _ := pp["row10_sum"].([]any)
	for i, x := range rs {
		if i < 3 {
			p.paperSum[i], _ = numOf(x)
		}
	}
	b := mapOf(e["budgets"])
	p.bFills, p.bReal, p.bRzN, p.fee, p.feeDay = n(b, "fills"), n(b, "realized"), n(b, "realized_n"), n(b, "fee_total"), n(b, "fee_day")
	p.latch, _ = b["latch"].(string)
	k := mapOf(e["keys"])
	sol := func(key string) int64 { x, _ := numOf(k[key]); return int64(x*1e9 + 0.5) }
	p.bFillsMax, p.bLossCap, p.feeDayCap, p.feeCap = n(k, "pf1_max_fills"), sol("pf1_loss_cap"), sol("pf1_fee_cap_day"), sol("pf1_fee_cap")
	if m := mapOf(e["model"]); m != nil {
		p.meta(true, m)
	}
	if t := mapOf(e["payers"]); t != nil {
		p.meta(false, t)
	}
}

// d63PD7Exits: the PD7 variants' live exits (pd7v6, pd7v4) and whether a dip63 key ever set them.
func (D *D52Acc) d63PD7Exits() ([2]int64, bool) {
	e := [2]int64{1, 2}
	keyed := false
	for i, k := range []string{"pd7v6_exit_slots", "pd7v4_exit_slots"} {
		if v := D.d63Ctl(k); v != "" && v != G.Dash {
			if n, err := strconv.ParseInt(v, 10, 64); err == nil {
				e[i], keyed = n, true
			}
		}
	}
	if D.d63 != nil && D.d63.exitStSeen {
		keyed = keyed || D.d63.exitKeyed
		e = D.d63.exitSt
	}
	return e, keyed
}

// any63: the run has a dip63 block (the Stats tab shows the dip52 panels).
func (D *D52Acc) any63() bool {
	if D == nil || D.d63 == nil {
		return false
	}
	_, keyed := D.d63PD7Exits()
	return D.d63.send != nil || D.d63.pf != nil || keyed
}
