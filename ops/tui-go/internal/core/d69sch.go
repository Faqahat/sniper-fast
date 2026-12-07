package core

// dip69 (engine 12-08, dipmon-go-69): the SCH block = the "scheduled dumper" pre-send arm (study sniper-newarm-1207; engine ps69_sch.rs;
// SCH_RECORDS.md). A run without an "sch" key in its control file writes none of these records / lines: no block, the snapshot / JSON
// exactly as dipmon-go-68's.
//
//   presend_sch_would_arm  a candidate passed the gates at the end of slot a - 1 {sid, mode, role, a, e, w (live id | null), not_armed}
//   presend_sch_skip       a gate refused it {why: sch_bag | sch_curve | sch_bots | ... | sch_blocked_armed (armed {w, kind})}
//   presend_sch_window_end a would-window's end with its final paper {end {why}, w_d50_in_window (THE stage-0 metric), w_sold_in_window,
//                          would_fill | null, paper {size, net (SOL | null)}, paper_t2 {the run's T2 size}}; no would-fill: paper.net = -bill
//   sch_status             every minute: the engine's own counts and stage0 {arms_per_day, arms_ok, w_in_window, w_in_ok,
//                          paper_msol_per_fill_t2, paper_ok, would_fills, model_msol}, live {...}, keys {...}   (one engine session)
//   sch_ledger             the ledger file {ok, wallets, pass_rule, built, days, first_day, last_day} | {ok: false, err, in_use}
//   sch_budget             a budget / stage-1 stop {why, what, stage1_stop, fills}: back to LOG, held
//   presend_live_ledger_mode {dip69: {sch: {sch: mode, sch_*: ..}}, was: {..}} (flattened into D.ctl by ctlNested, as MC1's); a refusal
//                          {ok: false, key, err}; HELD {ok: false, key: "sch", err: "held", kept: "log"}
//   LIVE                   the usual pre-send records tagged "kind": "sch" (arm / attempt / attempt_land / fill / disarm / exit / close /
//                          realized): looked at here, never consumed (they count in the run's NET as every other kind: d52.go's kind rows)
//   run_end.dip69_sch      the engine's totals;   log lines "SCH status: ...", "SCH BUDGET REACHED ...", "SCH STAGE-1 STOP ...",
//                          "SCH LEDGER ..." (shown only when the journal lacks their records)
// The STAGE-0 pass lines (the SPEC): would-arms 300-400 / day; W's >= 50% sell inside [a, e] >= 55% (the study's paper 70%); the paper
// at the T2 size >= half the model's 24.8 mSOL per would-fill and positive over >= 150 would-fills. The engine's own stage0 numbers win
// when a status record exists; else they are counted from the records. STAGE-1 (live 0.1 SOL x ~150 fills): budgets 150 fills / 0.3
// SOL failed-try fees per PKT day / 0.15 SOL realized loss; stops: mean (realized - failed-try fees) / fill < -2 mSOL after 60 fills,
// median tx_behind > 110 over the last 2 h (>= 5 fills; a later-slot fill counts as above).

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"strings"
)

const (
	d69ModelMsol = 24.8 // the study's PAPER per would-fill at the T2 size (FINDINGS 4)
	d69ArmsLo    = 300.0
	d69ArmsHi    = 400.0
	d69InWin     = 0.55
	d69Fills0    = 150 // stage 0's would-fills
	d69Recent    = 5   // recent SCH trades shown
)

type d69Day struct {
	arms, ended, fills int64
	net, netT2         float64
}

// d69Fill: one live SCH fill (its realized / exit joined by the window id).
type d69Fill struct {
	t, w, tb, into int64
	hasTb, hasInto bool
	wSold          bool
	mint           string
	pnl            int64
	hasPnl         bool
	exit           string
}

type d69Budget struct {
	why, what string
	stage     bool
	fills     int64
	t         int64
}

type d69Acc struct {
	t0, t1  int64 // the SCH records' time span (ns)
	status  map[string]any
	statusT int64
	ledger  map[string]any // the newest sch_ledger record
	// LOG: would-arms, skips, would-windows
	arms                      int64
	armMode, armRole, notArm  map[string]int64
	sidDay                    map[int64]string // would-arm sid -> its PKT day (this engine session; cleared at run_start)
	skips, blocked            map[string]int64
	ended                     int64
	ends                      map[string]int64
	d50In, wSoldIn, wouldFill int64
	paperNet                  [2]float64 // SCH size, the run's T2 size (SOL)
	paperN                    [2]int64   // would-fills with a known paper
	paperSize                 [2]float64
	days                      map[string]*d69Day
	// control
	budgets       []d69Budget
	heldT, liveT  int64 // the newest HELD refusal; the newest switch of "sch" to live
	lastRef       string
	refused       int64
	firstLiveArmT int64
	// LIVE (kind "sch")
	lArms           int64
	lEnds           map[string]int64
	tries, dryTries int64
	landRes         map[string]int64
	failed          int64 // landings neither ok nor unseen
	fee, feeN       int64 // failed tries' fees (lamports): res != ok with a fee (the run's accounting)
	feeDay          map[string]int64
	fills           []*d69Fill
	fillW           map[int64]*d69Fill
	real            d68Split
	exits           map[string]int64
	closed, unsold  int64
	// the engine's lines (fallbacks) and run_end
	statusLine, stopLine, ledgerLine string
	end                              map[string]any
}

var (
	d69Kind    = []byte(`"kind":"sch"`)
	d69Ctl     = []byte(`"dip69"`)
	d69PreRec  = []byte("presend_sch_")
	d69SchRec  = []byte("sch_")
	d69LiveEvs = map[string]bool{"presend_attempt": true, "presend_attempt_land": true, "presend_live_arm": true, "presend_live_fill": true,
		"presend_live_disarm": true, "presend_live_exit": true, "presend_live_close": true, "presend_live_realized": true}
)

func (D *D52Acc) d69a() *d69Acc {
	if D.d69 == nil {
		D.d69 = &d69Acc{armMode: map[string]int64{}, armRole: map[string]int64{}, notArm: map[string]int64{}, sidDay: map[int64]string{}, skips: map[string]int64{},
			blocked: map[string]int64{}, ends: map[string]int64{}, days: map[string]*d69Day{}, lEnds: map[string]int64{}, landRes: map[string]int64{},
			feeDay: map[string]int64{}, fillW: map[int64]*d69Fill{}, exits: map[string]int64{}}
	}
	return D.d69
}

func (A *d69Acc) day(k string) *d69Day {
	d := A.days[k]
	if d == nil {
		d = &d69Day{}
		A.days[k] = d
	}
	return d
}

// d69Feed: SCH's own records (consumed); its kind's live records and its control records (looked at, never consumed).
func (D *D52Acc) d69Feed(ev, line []byte) bool {
	own := bytes.HasPrefix(ev, d69PreRec) || bytes.HasPrefix(ev, d69SchRec)
	switch {
	case own:
	case d69LiveEvs[string(ev)]:
		if !bytes.Contains(line, d69Kind) {
			return false
		}
	case string(ev) == "presend_live_ledger_mode":
		if !bytes.Contains(line, d69Ctl) {
			return false
		}
	case string(ev) == "run_start": // a new engine session: its would-window ids start again at 1
		if D.d69 != nil {
			D.d69.sidDay = map[int64]string{}
		}
		return false
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return own
	}
	if !own && string(ev) != "presend_live_ledger_mode" {
		if k, _ := o["kind"].(string); k != "sch" { // the substring sat in a nested object
			return false
		}
	}
	if string(ev) == "presend_live_ledger_mode" && D.d69 == nil && !d69CtlRec(o) {
		return false
	}
	A := D.d69a()
	t := int64(0)
	if x, ok := numOf(o["t"]); ok && x > 0 {
		t = int64(x)
		if A.t0 == 0 || t < A.t0 {
			A.t0 = t
		}
		if t > A.t1 {
			A.t1 = t
		}
	}
	w := int64(-1)
	if x, ok := numOf(o["w"]); ok {
		w = int64(x)
	}
	str := func(m map[string]any, k string) string { s, _ := m[k].(string); return s }
	switch string(ev) {
	case "presend_sch_would_arm":
		A.arms++
		A.armMode[orQ(str(o, "mode"))]++
		A.armRole[orQ(str(o, "role"))]++
		if na := str(o, "not_armed"); na != "" {
			A.notArm[na]++
		}
		d := pktDay(t)
		A.day(d).arms++
		if x, ok := numOf(o["sid"]); ok && len(A.sidDay) < 1<<20 {
			A.sidDay[int64(x)] = d
		}
	case "presend_sch_skip":
		A.skips[orQ(str(o, "why"))]++
		if a := mapOf(o["armed"]); a != nil {
			A.blocked[KindName(normKind(str(a, "kind")))]++
		}
	case "presend_sch_window_end":
		A.ended++
		A.ends[orQ(str(mapOf(o["end"]), "why"))]++
		if b, _ := o["w_d50_in_window"].(bool); b {
			A.d50In++
		}
		if b, _ := o["w_sold_in_window"].(bool); b {
			A.wSoldIn++
		}
		fill := o["would_fill"] != nil
		if fill {
			A.wouldFill++
		}
		d := pktDay(t) // the arm's day (the engine's paper_days) when its would-arm is in the file
		if x, ok := numOf(o["sid"]); ok {
			if ad, ok := A.sidDay[int64(x)]; ok {
				d = ad
			}
		}
		dd := A.day(d)
		dd.ended++
		if fill {
			dd.fills++
		}
		for z, k := range []string{"paper", "paper_t2"} {
			p := mapOf(o[k])
			if s, ok := numOf(p["size"]); ok && s > 0 {
				A.paperSize[z] = s
			}
			n, ok := numOf(p["net"])
			if !ok { // a would-fill whose paper is unknown (the engine leaves it out too)
				continue
			}
			A.paperNet[z] += n
			if fill {
				A.paperN[z]++
			}
			if z == 0 {
				dd.net += n
			} else {
				dd.netT2 += n
			}
		}
	case "sch_status":
		A.status, A.statusT = o, t
	case "sch_ledger":
		A.ledger = o
	case "sch_budget":
		st, _ := o["stage1_stop"].(bool)
		f, _ := numOf(o["fills"])
		A.budgets = append(A.budgets, d69Budget{why: str(o, "why"), what: str(o, "what"), stage: st, fills: int64(f), t: t})
		if len(A.budgets) > 32 {
			A.budgets = A.budgets[len(A.budgets)-32:]
		}
	case "presend_live_ledger_mode":
		if ok, _ := o["ok"].(bool); !ok {
			k := str(o, "key")
			e := str(o, "err")
			switch {
			case k == "sch" && e == "held":
				A.heldT = t
			case k == "sch" || strings.HasPrefix(k, "sch_"):
				A.refused++
				A.lastRef = k + ": " + e
			}
			return false
		}
		now := str(mapOf(mapOf(o["dip69"])["sch"]), "sch")
		was := str(mapOf(mapOf(mapOf(o["was"])["dip69"])["sch"]), "sch")
		if now == "live" && was != "live" {
			A.liveT = t
		}
		return false
	// LIVE
	case "presend_live_arm":
		A.lArms++
		if A.firstLiveArmT == 0 {
			A.firstLiveArmT = t
		}
		return false
	case "presend_live_disarm":
		A.lEnds[orQ(str(o, "why"))]++
		return false
	case "presend_attempt":
		if d, _ := o["dry"].(bool); d {
			A.dryTries++
		} else {
			A.tries++
		}
		return false
	case "presend_attempt_land":
		r := str(o, "res")
		A.landRes[orQ(r)]++
		if r != "ok" && r != "unseen" {
			A.failed++
		}
		if f, ok := numOf(o["fee"]); ok && f != 0 && r != "ok" {
			A.fee += int64(f)
			A.feeN++
			lt := t
			if lt == 0 {
				x, _ := numOf(o["t_send"])
				lt = int64(x)
			}
			A.feeDay[pktDay(lt)] += int64(f)
		}
		return false
	case "presend_live_fill":
		if w >= 0 && A.fillW[w] != nil { // a second try of the same window filled: one position
			return false
		}
		f := &d69Fill{t: t, w: w, mint: str(o, "mint")}
		s := mapOf(o["sch"])
		tbv, has := s["tx_behind"]
		if !has {
			tbv = o["tx_behind"]
		}
		if x, ok := numOf(tbv); ok {
			f.tb, f.hasTb = int64(x), true
		}
		if x, ok := numOf(s["slots_into_window"]); ok {
			f.into, f.hasInto = int64(x), true
		}
		f.wSold, _ = s["w_sold_before"].(bool)
		if len(A.fills) < 100000 {
			A.fills = append(A.fills, f)
		}
		if w >= 0 {
			A.fillW[w] = f
		}
		A.real.fills++
		return false
	case "presend_live_exit":
		y := str(o, "why")
		A.exits[orQ(y)]++
		if f := A.fillW[w]; f != nil && f.exit == "" {
			f.exit = y
		}
		return false
	case "presend_live_close":
		A.closed++
		if r := str(o, "result"); r != "" && r != "sold" {
			A.unsold++
		}
		if f := A.fillW[w]; f != nil && f.exit == "" {
			f.exit = str(o, "exit_why")
		}
		return false
	case "presend_live_realized":
		p, ok := numOf(o["pnl"])
		if !ok {
			return false
		}
		A.real.add(int64(p))
		if f := A.fillW[w]; f != nil && !f.hasPnl {
			f.pnl, f.hasPnl = int64(p), true
		}
		return false
	}
	return own
}

// d69CtlRec: a ledger-mode record of SCH's (its nested keys, a refusal of an sch key, the budget's switch back to log).
func d69CtlRec(o map[string]any) bool {
	if mapOf(mapOf(o["dip69"])["sch"]) != nil {
		return true
	}
	k, _ := o["key"].(string)
	return k == "sch" || strings.HasPrefix(k, "sch_")
}

// d69Line: the engine's SCH log lines (true: an SCH line, nothing else reads it).
func (D *D52Acc) d69Line(st string) bool {
	if D == nil || !strings.HasPrefix(st, "SCH ") {
		return false
	}
	switch {
	case strings.HasPrefix(st, "SCH status: "):
		D.d69a().statusLine = st
	case strings.HasPrefix(st, "SCH BUDGET REACHED") || strings.HasPrefix(st, "SCH STAGE-1 STOP"):
		D.d69a().stopLine = st
	case strings.HasPrefix(st, "SCH LEDGER "):
		D.d69a().ledgerLine = st
	case strings.HasPrefix(st, "SCH WOULD ARM") || strings.HasPrefix(st, "SCH ARM") || strings.HasPrefix(st, "SCH QUIET STOP"):
		D.d69a()
	default:
		return false
	}
	return true
}

// d69End: run_end.dip69_sch (the engine's totals).
func (D *D52Acc) d69End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip69_sch"]); m != nil {
			D.d69a().end = m
		}
	}
}

// d69Mark: a pass line's verdict word.
func d69Mark(ok, wait bool) string {
	switch {
	case wait:
		return "wait"
	case ok:
		return "ok"
	}
	return "no"
}

func d69Pct(a, b int64) string {
	if b <= 0 {
		return G.Dash
	}
	return fmt.Sprintf("%.0f%%", 100*float64(a)/float64(b))
}

// d69Skips: "sch_bag 3 sch_curve 2" -> "bag 3 curve 2" (the engine's status line's words).
func d69Skips(m map[string]int64) string {
	var out []string
	for _, k := range d68Keys(m) {
		out = append(out, strings.TrimPrefix(k, "sch_")+" "+IC(m[k]))
	}
	return strings.Join(out, " ")
}

func d69I64(m map[string]any) map[string]int64 {
	out := map[string]int64{}
	for k, v := range m {
		if x, ok := numOf(v); ok {
			out[k] = int64(x)
		}
	}
	return out
}

// secD69: the SCH block (nil: no SCH record / line / key in the file).
func (D *D52Acc) secD69(v *View) *D43Section {
	A := D.d69
	_, keyed := D.ctl["sch"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d69a()
	}
	s := &D43Section{Key: "d69sch", Title: "SCH (dip69: the scheduled dumper: a ledger wallet's first 3% crossing arms its clock's window [a, e]; LOG = would-windows + PAPER, never in the run total; LIVE = T2-path windows, kind \"sch\")",
		JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.status
	keys := mapOf(st["keys"])
	if keys == nil {
		keys = mapOf(A.end["keys"])
	}
	key := func(k, def string) string {
		if v, ok := keys[k]; ok && v != nil {
			b, _ := json.Marshal(v)
			return strings.Trim(string(b), `"`)
		}
		if c, ok := D.ctl[k]; ok && c.Val != "" && c.Val != G.Dash {
			return strings.Trim(c.Val, `"`)
		}
		return def
	}
	keyF := func(k string, def float64) float64 {
		var x float64
		if json.Unmarshal([]byte(key(k, "")), &x) == nil {
			return x
		}
		return def
	}
	// the mode: the newer of the control file's and the engine's minute status (a budget / a hold is the status's), run_end last
	mode, mt := "off", int64(0)
	if c, ok := D.ctl["sch"]; ok && c.Val != "" {
		mode, mt = strings.Trim(c.Val, `"`), c.T
	}
	if m, ok := st["mode"].(string); ok && m != "" && A.statusT >= mt {
		mode = m
	}
	if m, ok := A.end["mode"].(string); ok && m != "" {
		mode = m
	}
	held := A.heldT > A.liveT && A.heldT > 0
	if h, ok := st["held"].(bool); ok && A.statusT >= max(A.heldT, A.liveT) {
		held = h
	}
	if h, ok := A.end["held"].(bool); ok {
		held = h
	}
	// the budget / stop in force: the newest sch_budget after the last switch to live; the status when it is newer
	var bud *d69Budget
	if n := len(A.budgets); n > 0 && A.budgets[n-1].t >= A.liveT {
		bud = &A.budgets[n-1]
	}
	if st != nil {
		var last int64
		if bud != nil {
			last = bud.t
		}
		if A.statusT >= max(last, A.liveT) {
			bud = nil
			if b, _ := st["budget"].(string); b != "" {
				bw, _ := st["budget_what"].(string)
				bud = &d69Budget{why: b, what: bw, stage: b == "sch_stop_mean" || b == "sch_stop_landing", t: A.statusT}
			}
		}
	}
	if b, _ := A.end["budget"].(string); b != "" && bud == nil {
		bud = &d69Budget{why: b, stage: b == "sch_stop_mean" || b == "sch_stop_landing"}
	}
	l := "SCH " + upper(mode)
	if held {
		l += " (live HELD at log: write \"log\", then \"live\")"
	}
	if bud != nil {
		if bud.stage {
			l += " STAGE-1 STOP " + bud.why
		} else {
			l += " BUDGET " + bud.why
		}
		if bud.what != "" {
			l += " (" + bud.what + ")"
		}
		l += ": back to LOG, held"
		s.Tones[len(s.Lines)] = "warn"
	}
	// the ledger: the newest record, else the status's copy, else the log line
	led := A.ledger
	if led == nil {
		led = mapOf(st["ledger"])
	}
	switch {
	case led == nil && A.ledgerLine != "":
		l += sep + strings.TrimPrefix(A.ledgerLine, "SCH ")
		if strings.Contains(A.ledgerLine, "NOT loaded") && !strings.Contains(A.ledgerLine, "the old one stays") && mode != "off" {
			s.Tones[len(s.Lines)] = "warn"
		}
	case led == nil:
		l += sep + "ledger NOT loaded (nothing arms)"
		if mode != "off" {
			s.Tones[len(s.Lines)] = "warn"
		}
	case led["ok"] == false:
		e, _ := led["err"].(string)
		l += sep + "ledger NOT loaded (" + e + ")"
		if iu, _ := led["in_use"].(bool); iu {
			l += ", the old one stays"
		} else {
			l += ": nothing arms"
			if mode != "off" {
				s.Tones[len(s.Lines)] = "warn"
			}
		}
	default:
		l += sep + "ledger " + IC(int64(d68Num(led["wallets"]))) + " wallets (" + IC(int64(d68Num(led["pass_rule"]))) + " pass the rule)"
		if b, _ := led["built"].(string); b != "" {
			l += ", built " + b
		}
		if dn, ok := numOf(led["days"]); ok {
			l += ", " + IC(int64(dn)) + " days"
			f, _ := led["first_day"].(string)
			la, _ := led["last_day"].(string)
			if f != "" || la != "" {
				l += " " + orDash(f) + ".." + orDash(la)
			}
		}
	}
	if st != nil {
		l += sep + "crossings " + IC(int64(d68Num(st["crossings"]))) + " (ledger wallets " + IC(int64(d68Num(st["ledger_crossings"]))) + ", candidates " +
			IC(int64(d68Num(st["cands"]))) + ", pending " + IC(int64(d68Num(st["pending"]))) + ")"
	}
	l += sep + "size " + key("sch_size", "0.1") + " SOL, k " + key("sch_k", "12")
	if A.lastRef != "" {
		l += sep + "REFUSED " + IC(A.refused) + " (last " + A.lastRef + ")"
	}
	s.Lines = append(s.Lines, l)
	// the would-arms
	hours := float64(A.t1-A.t0) / 3.6e12
	perDay := 0.0
	if hours > 0.5 {
		perDay = float64(A.arms) / hours * 24
	}
	l = "  would-arms " + IC(A.arms)
	if perDay > 0 {
		l += fmt.Sprintf(" (%.0f / day over %.1f h)", perDay, hours)
	}
	if len(A.armRole) > 0 {
		l += ", by role " + flatCounts(A.armRole)
	}
	if len(A.armMode) > 1 {
		l += ", by mode " + flatCounts(A.armMode)
	}
	skips := A.skips
	if len(skips) == 0 && st != nil {
		skips = d69I64(mapOf(st["skips"]))
	}
	if len(skips) > 0 {
		l += sep + "skips " + d69Skips(skips)
	}
	if len(A.blocked) > 0 {
		l += " (armed window: " + flatCounts(A.blocked) + ")"
	}
	if st != nil {
		l += sep + "open " + IC(int64(d68Num(st["open"])))
	}
	s.Lines = append(s.Lines, l)
	// the would-windows
	l = "  ended " + IC(A.ended)
	if len(A.ends) > 0 {
		l += " (" + flatCounts(A.ends) + ")"
	}
	l += sep + "W's >= 50% sell in [a, e] " + IC(A.d50In) + " (" + d69Pct(A.d50In, A.ended) + ")" + sep + "W sold after the arm in the window " + IC(A.wSoldIn) +
		" (" + d69Pct(A.wSoldIn, A.ended) + ")" + sep + "would-fills " + IC(A.wouldFill) + " (" + d69Pct(A.wouldFill, A.ended) + " of the ended)"
	s.Lines = append(s.Lines, l)
	// the paper
	msol := 0.0
	if A.paperN[1] > 0 {
		msol = A.paperNet[1] / float64(A.paperN[1]) * 1e3
	}
	l = fmt.Sprintf("  PAPER (log, never in the run total): net %+.4f SOL at %s SOL (%s would-fills)", A.paperNet[0], d69Size(A.paperSize[0], key("sch_size", "0.1")), IC(A.paperN[0])) +
		sep + fmt.Sprintf("%+.4f SOL at the T2 size %s (%s) = %+.1f mSOL per would-fill (the model %.1f: pass >= %.1f)", A.paperNet[1], d69Size(A.paperSize[1], "?"),
		IC(A.paperN[1]), msol, d69ModelMsol, d69ModelMsol/2)
	s.Lines = append(s.Lines, l)
	var dl []string
	jd := &JObj{}
	for _, d := range d68Keys(A.days) {
		x := A.days[d]
		name := d
		if name == "" {
			name = "?"
		}
		dl = append(dl, fmt.Sprintf("%s arms %s ended %s would-fills %s paper %+.4f / T2 %+.4f", name, IC(x.arms), IC(x.ended), IC(x.fills), x.net, x.netT2))
		jd.Set(name, (&JObj{}).Set("arms", x.arms).Set("ended", x.ended).Set("fills", x.fills).Set("net", x.net).Set("net_t2", x.netT2))
	}
	if len(dl) > 0 {
		s.Lines = append(s.Lines, "  by PKT day (arm day): "+strings.Join(dl, " | "))
	}
	// STAGE 0: the engine's numbers (its status) or the records'
	src := "counted from the records"
	sArms, sIn, sM, sN := perDay, 0.0, msol, A.paperN[1]
	if A.ended > 0 {
		sIn = float64(A.d50In) / float64(A.ended)
	}
	armsOK, inOK := sArms >= d69ArmsLo && sArms <= d69ArmsHi, sIn >= d69InWin
	armsWait, inWait := hours <= 0.5, A.ended == 0
	paperOK := sN >= d69Fills0 && sM >= d69ModelMsol/2 && A.paperNet[1] > 0
	if s0 := mapOf(st["stage0"]); s0 != nil {
		src = "the engine's status " + T12(float64(A.statusT), false)
		sArms, sIn, sM = d68Num(s0["arms_per_day"]), d68Num(s0["w_in_window"]), d68Num(s0["paper_msol_per_fill_t2"])
		sN = int64(d68Num(s0["would_fills"]))
		armsOK, _ = s0["arms_ok"].(bool)
		inOK, _ = s0["w_in_ok"].(bool)
		paperOK, _ = s0["paper_ok"].(bool)
		armsWait, inWait = false, d68Num(st["ended"]) == 0
	}
	paperWait := sN < d69Fills0 && !paperOK
	l = fmt.Sprintf("  STAGE-0 (log, 2-3 days): would-arms/day %.0f [%s] (pass %.0f-%.0f)", sArms, d69Mark(armsOK, armsWait), d69ArmsLo, d69ArmsHi) +
		sep + fmt.Sprintf("W's >= 50%% sell in the window %.0f%% [%s] (pass >= %.0f%%; the study's paper 70%%)", 100*sIn, d69Mark(inOK, inWait), 100*d69InWin) +
		sep + fmt.Sprintf("paper %+.1f mSOL per would-fill at the T2 size [%s] (pass >= %.1f and positive over >= %d: n %s)", sM, d69Mark(paperOK, paperWait),
		d69ModelMsol/2, d69Fills0, IC(sN)) + sep + src
	if armsOK && inOK && paperOK {
		s.Tones[len(s.Lines)] = "pos"
	}
	s.Lines = append(s.Lines, l)
	if st == nil && A.statusLine != "" {
		s.Lines = append(s.Lines, "  the engine's last status line: "+A.statusLine)
	}
	// LIVE
	lv := mapOf(st["live"])
	var kr *ArmKindAgg
	if v != nil {
		for i := range v.Kinds {
			if v.Kinds[i].Kind == "sch" {
				kr = &v.Kinds[i]
			}
		}
	}
	nFills := int64(len(A.fills))
	if A.lArms > 0 || A.tries > 0 || nFills > 0 || mode == "live" || len(A.notArm) > 0 || d68Num(lv["arms"]) > 0 || len(A.budgets) > 0 || A.stopLine != "" {
		l = "  LIVE: arms " + IC(A.lArms)
		if len(A.notArm) > 0 {
			l += " (would-arms not armed: " + flatCounts(A.notArm) + ")"
		}
		if lv != nil {
			l += ", open " + IC(int64(d68Num(lv["open"])))
		}
		if len(A.lEnds) > 0 {
			l += sep + "ends " + flatCounts(A.lEnds)
		}
		l += sep + "tries " + IC(A.tries)
		if A.dryTries > 0 {
			l += " (+ dry " + IC(A.dryTries) + ")"
		}
		if len(A.landRes) > 0 {
			l += sep + "landings " + flatCounts(A.landRes)
		}
		l += sep + "failed " + IC(A.failed)
		s.Lines = append(s.Lines, l)
		// fills, realized, NET
		var tbs []int64
		var later, le30, wsold int64
		for _, f := range A.fills {
			if f.hasTb {
				tbs = append(tbs, f.tb)
				if f.tb <= 30 {
					le30++
				}
			} else {
				later++
			}
			if f.wSold {
				wsold++
			}
		}
		today := pktDay(A.t1)
		feeToday := A.feeDay[today]
		if A.feeN == 0 && lv != nil {
			feeToday = int64(d68Num(lv["fee_today"]))
		}
		net := A.real.sum - A.fee
		l = "  fills " + IC(nFills)
		if nFills > 0 {
			med := G.Dash
			if m, ok := d63Med(tbs); ok {
				med = IC(m)
			}
			l += " (tx_behind median " + med + ", <= 30 " + d69Pct(le30, nFills) + ", later slot " + IC(later) + "; W sold before " + IC(wsold) + ")"
		}
		l += sep + "W / L " + IC(A.real.nWin) + " / " + IC(A.real.nLoss) + sep + "REALIZED " + SolS(A.real.sum) + " SOL (" + IC(A.real.n) + " known)" + sep +
			"failed-try fees " + SolAuto(-A.fee) + " SOL (" + IC(A.feeN) + "; today " + SolAuto(-feeToday) + " SOL)" + sep + "NET " + SolS(net) + " SOL (realized - failed fees)"
		if len(A.exits) > 0 {
			l += sep + "exits " + flatCounts(A.exits)
		}
		if kr != nil {
			l += sep + "in the run's NET: the SCH row " + SolS(kr.Net) + " SOL (rent back " + SolS(kr.Rent) + " SOL)" // never the words "RUN P&L": scripts grep that line
		}
		s.Lines = append(s.Lines, l)
		// the budgets
		maxF, feeCap, lossCap := keyF("sch_max_fills", 150), keyF("sch_fee_cap", 0.3), keyF("sch_loss_cap", 0.15)
		loss := math.Max(0, -float64(A.real.sum)/LAM)
		hitF, hitFee, hitLoss := float64(nFills) >= maxF, float64(feeToday)/LAM >= feeCap, loss >= lossCap
		l = "  budgets (LIVE -> back to LOG): fills " + IC(nFills) + " / " + key("sch_max_fills", "150") + sep + "failed-try fees today " + F(float64(feeToday)/LAM, 4) + " / " +
			key("sch_fee_cap", "0.3") + " SOL" + sep + "realized loss " + F(loss, 4) + " / " + key("sch_loss_cap", "0.15") + " SOL" + sep + "size " + key("sch_size", "0.1") + " SOL, " +
			key("sch_k", "12") + " tries / slot"
		if hitF || hitFee || hitLoss {
			s.Tones[len(s.Lines)] = "warn"
			l += " | REACHED"
		}
		s.Lines = append(s.Lines, l)
		// the stage-1 stops
		after, meanStop := keyF("sch_stop_after", 60), keyF("sch_stop_mean", -2)
		mean := 0.0
		if nFills > 0 {
			mean = float64(net) / float64(nFills) / 1e6
		}
		mw := "wait " + IC(nFills) + " / " + key("sch_stop_after", "60")
		stop := false
		if float64(nFills) >= after && float64(A.real.n) >= after {
			mw = "ok"
			if mean < meanStop {
				mw, stop = "STOP", true
			}
		}
		span := int64(keyF("sch_stop_hours", 2) * 3.6e12)
		stx := keyF("sch_stop_tx", 110)
		var recent []int64
		for _, f := range A.fills {
			if f.t+span >= A.t1 {
				x := int64(math.MaxInt64)
				if f.hasTb {
					x = f.tb
				}
				recent = append(recent, x)
			}
		}
		since := A.liveT
		if since == 0 {
			since = A.firstLiveArmT
		}
		tw, med := "wait", G.Dash
		if m, ok := d63Med(recent); ok {
			med = IC(m)
			if m == math.MaxInt64 {
				med = "later slot"
			}
			if len(recent) >= 5 && since > 0 && A.t1-since >= span {
				tw = "ok"
				if float64(m) > stx {
					tw, stop = "STOP", true
				}
			}
		}
		l = fmt.Sprintf("  STAGE-1 stops: (realized - failed fees) / fill %+.2f mSOL [%s] (stop < %s after %s fills)", mean, mw, key("sch_stop_mean", "-2"), key("sch_stop_after", "60")) +
			sep + "median tx_behind of the last " + key("sch_stop_hours", "2") + " h " + med + " over " + IC(int64(len(recent))) + " fills [" + tw + "] (stop > " + key("sch_stop_tx", "110") +
			", >= 5 fills, live >= that long)"
		if stop {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
		if len(A.budgets) > 0 {
			var bl []string
			for _, b := range A.budgets {
				w := "BUDGET"
				if b.stage {
					w = "STAGE-1 STOP"
				}
				x := T12(float64(b.t), false) + " " + w + " " + b.why
				if b.what != "" {
					x += " (" + b.what + ")"
				}
				bl = append(bl, x)
			}
			s.Lines = append(s.Lines, "  budget / stop events: "+strings.Join(bl, " | "))
		} else if A.stopLine != "" {
			s.Lines = append(s.Lines, "  the engine's line: "+A.stopLine)
		}
		// the recent SCH trades (newest first)
		for i := len(A.fills) - 1; i >= 0 && i >= len(A.fills)-d69Recent; i-- {
			f := A.fills[i]
			tb := "later slot"
			if f.hasTb {
				tb = IC(f.tb) + " tx"
			}
			x := "    " + T12(float64(f.t), true) + "  SCH " + RuneSlice(f.mint, 8) + "  behind " + tb
			if f.hasInto {
				x += ", slot a+" + IC(f.into)
			}
			if f.wSold {
				x += ", W sold before"
			}
			if f.hasPnl {
				x += "  " + SolS(f.pnl) + " SOL"
				if f.exit != "" {
					x += " (" + f.exit + ")"
				}
			} else {
				x += "  open"
			}
			s.Lines = append(s.Lines, x)
		}
	}
	if len(A.end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip69_sch: "+joinS(flatKV(A.end, ""), ", "))
	}
	bj := any(nil)
	if bud != nil {
		bj = (&JObj{}).Set("why", bud.why).Set("what", bud.what).Set("stage1_stop", bud.stage)
	}
	J.Set("mode", mode).Set("held", held).Set("budget", bj).Set("would_arms", A.arms).Set("per_day", perDay).Set("by_role", d69J(A.armRole)).Set("skips", d69J(skips)).
		Set("blocked", d69J(A.blocked)).Set("ended", A.ended).Set("ends", d69J(A.ends)).Set("w_d50_in", A.d50In).Set("w_sold_in", A.wSoldIn).Set("would_fills", A.wouldFill).
		Set("paper_net", A.paperNet[0]).Set("paper_n", A.paperN[0]).Set("paper_net_t2", A.paperNet[1]).Set("paper_n_t2", A.paperN[1]).Set("paper_msol_per_fill_t2", msol).
		Set("days", jd).Set("stage0", (&JObj{}).Set("arms_per_day", sArms).Set("arms_ok", armsOK).Set("w_in_window", sIn).Set("w_in_ok", inOK).Set("paper_msol_per_fill_t2", sM).
		Set("paper_ok", paperOK).Set("would_fills", sN).Set("src", src)).
		Set("live_arms", A.lArms).Set("not_armed", d69J(A.notArm)).Set("tries", A.tries).Set("land_res", d69J(A.landRes)).Set("failed", A.failed).Set("fee_failed", A.fee).
		Set("fee_failed_n", A.feeN).Set("fills", nFills).Set("realized", A.real.json()).Set("net", A.real.sum-A.fee).Set("exits", d69J(A.exits))
	return s
}

// d69Size: a size as the records give it (SOL), else the key's text.
func d69Size(x float64, def string) string {
	if x > 0 {
		return fmt.Sprintf("%.3f", x)
	}
	return def
}

// d69J: counts as a JSON object (keys sorted).
func d69J(m map[string]int64) *JObj {
	o := &JObj{}
	for _, k := range d68Keys(m) {
		o.Set(k, m[k])
	}
	return o
}
