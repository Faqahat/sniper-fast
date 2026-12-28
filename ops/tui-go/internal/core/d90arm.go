package core

// dip90 (engine 12-22, dipmon-go-90): THE STATE ARMS' BLOCKS. BOUNCER (ticker BN1; journal kind, mode key and record / key prefix "bn1")
// and, on the same shape, SEER (SR1, "sr1"). One table entry per arm (d90Specs): its block, its name in the kind tables and CONTROL
// STATE, its short type in the trades. A journal without a record of an arm has no block of it and nothing else changes: the snapshot /
// JSON exactly as dipmon-go-89's.
//
//   <k>_status      once a minute: THE LAST ONE is the block's source (mode, held, budget, preload, ledger, core, windows / open /
//                   waiting, not_armed, ends, paper, live, notes, saves, speed_us, keys); run_end's part (dip90_bouncer) over it after
//                   the run's end
//   <k>_arm         a window opened (mode, cw, w = its live window or null, waited_ms, would = what RA's / T2's arm rules would say)
//   <k>_skip        a window not armed (why, detail, waits)
//   <k>_window_end  (cw, w, why, lo, hi, papers)
//   <k>_paper       a >= limit dump inside a window (w, seller_is_holder, lag2, drop)
//   <k>_preload / <k>_save / <k>_budget
//   LIVE            the T2 machinery's own records with "kind": "<k>" (presend_live_arm, presend_attempt, presend_attempt_land,
//                   presend_live_disarm / _fill / _exit / _sell_land / _close / _realized / _late_fill / _orphan). LOOKED AT here, never
//                   consumed: the model counts them as every arm kind's (the arm's row of P&L BY ARM KIND, the RUN P&L).
//   paper_status    the common paper's arm row of kind "<k>" (windows, would_fills, paper_fills, paper_sol, sigma_sol, ...): the block's
//                   expected fills and PAPER P&L. PAPER: never part of the run total.
//   The keys come through presend_live_ledger_mode {dip90: {changed keys}} into D.ctl (the generic reader): CONTROL STATE.
// T2 / re-arm arm records may carry "bn1": {...} / "bn1_mult" (the ledger's notes on the other arms): nothing here reads them.

import (
	"bytes"
	"encoding/json"
	"sort"
	"strconv"
	"strings"
)

// d90Spec: one state arm. A new arm of the same shape is one more entry of d90Specs.
type d90Spec struct {
	Kind string // the journal kind, the mode key, the prefix of its records ("bn1_status") and keys ("bn1_limit")
	Tick string // its short type in the trades tables (3 cells)
	Name string // its name (kind tables, CONTROL STATE, the block)
	Sec  string // the block's key in the snapshot JSON
	Rule string // the block title's words
	// run_end's part (run_end.<key> or run_end.presend_live.<key>)
	EndKeys []string
	// the arm's own keys beside the shared ones (suffix -> its words in CONTROL STATE); the keys whose value is a file path
	Own   map[string]string
	Paths []string
	// dip92 RECON: the arm has no ledger, no preload and no _paper record of its own (its list and tap: the RECORD RULES block)
	NoLedger bool
}

var d90Specs = []d90Spec{
	{Kind: "bn1", Tick: "BN1", Name: "BOUNCER", Sec: "d90bn1",
		Rule:    "dip90 dump-ledger arm: a wallet whose big dumps bounced holds >= bn1_hold_pct of a young token -> a window on the re-arm path; PAPER = the common paper, never part of the run total",
		EndKeys: []string{"dip90_bouncer", "dip90_bn1"},
		Own: map[string]string{"hold_pct": "holder %", "first_slots": "first-buy slots", "bots_min": "bots min", "preload": "ledger preload", "state": "ledger state file",
			"ra_mult": "RA size tier"},
		Paths: []string{"preload", "state"}},
	{Kind: "sr1", Tick: "SR1", Name: "SEER", Sec: "d90sr1",
		Rule:    "dip90 model arm: a state scored >= its threshold -> a window on the re-arm path; PAPER = the common paper, never part of the run total",
		EndKeys: []string{"dip90_seer", "dip90_sr1"},
		Own:     map[string]string{"thr": "threshold", "log_thr": "log threshold", "preload": "tables preload", "model": "model file", "model_sha256": "model sha256",
			"need": "both rules / one", "allow_single": "one rule alone in live", "rec_w2": "weight of REC2", "rec_min": "record strength at least", "rec_max_slots": "record slots per token",
			"rec_idle_slots": "no trade for", "rec_max_vsol": "curve below", "land_slots": "landing slots per decision", "model_max_age_h": "model age at most (h)"},
		Paths:   []string{"preload", "model", "state"}},
	// dip92 RECON (ps92_rec1.rs): the same records (rec1_arm / _skip / _window_end / _status / _budget; it has no ledger, preload or
	// _paper record of its own: its list and tap are dip91's, the RECORD RULES block)
	{Kind: "rec1", Tick: "RC1", Name: "RECON", Sec: "d92rec1",
		Rule:     "dip92 record arm: any standard token, only in slots with REC(s-6..s-2) > rec1_min5 and REC(s-2) > rec1_min2 (rivals with a good recent record are trying it); PAPER = the common paper, never part of the run total",
		EndKeys:  []string{"dip92_recon", "dip92_rec1"},
		Own:      map[string]string{"min5": "REC(s-6..s-2) above", "min2": "REC(s-2) above", "max_slots": "slots per token"},
		NoLedger: true},
}

// d90KeyNames: the keys every state arm has (ps90_x.rs XSUF), their words in CONTROL STATE.
var d90KeyNames = map[string]string{"cap": "window cap (slots)", "limit": "limit (price drop)", "size": "size", "k": "tries per slot", "max_windows": "max live windows",
	"cooldown": "cooldown (slots)", "exit_slots": "exit slots", "exit_ms": "exit ms", "botdepth": "BOT DEPTH gate", "rivalgate": "rival gate", "max_fills": "fills budget",
	"fee_cap": "failed-try fee cap", "loss_cap": "loss cap"}

// d90Defs: the shared budgets' defaults (XKeys::defaults), used only while no record said the keys.
var d90Defs = map[string]string{"max_fills": "100", "fee_cap": "0.3", "loss_cap": "0.3"}

var (
	d90ByKind = map[string]*d90Spec{}
	// kindTags: the arm kinds whose short type in the trades tables is not their name (the state arms' tickers).
	kindTags = map[string]string{}
	d90Paths = map[string]bool{}
)

func init() {
	for i := range d90Specs {
		s := &d90Specs[i]
		d90ByKind[s.Kind] = s
		kindNames[s.Kind] = s.Name
		kindTags[s.Kind] = s.Tick
		for suf, n := range d90KeyNames {
			ctlNames[s.Kind+"_"+suf] = s.Name + " " + n
		}
		for suf, n := range s.Own {
			ctlNames[s.Kind+"_"+suf] = s.Name + " " + n
		}
		for _, p := range s.Paths {
			d90Paths[s.Kind+"_"+p] = true
		}
	}
}

// d90PathKey: a state arm's key whose value is a file path (CONTROL STATE prints it as written).
func d90PathKey(k string) bool { return d90Paths[k] }

// notT2Path: a fill record's kind that is not a T2 window's: the re-arm's, a state arm's (a re-arm-path window of its own kind).
func notT2Path(kind string) bool { return kind == "rearm" || d90ByKind[kind] != nil }

// d90Live: an arm's T2-machinery records (the whole file).
type d90Live struct {
	arms, tries, dry, lands, failed, feeFailed int64
	fills, spend                               int64
	real, realN, wins                          int64
	closed, unsold, sells, late, orphan        int64
	res, exits, ends                           map[string]int64
}

// d90Arms: the state arms that have a record in the file, by kind.
type d90Arms map[string]*d90Acc

type d90Acc struct {
	sp *d90Spec
	// the minute status: the last one, how many; a run_start came after the arm's first record (newStart), and records of the arm after
	// it (restarts: the status counts one engine start, the records the whole file)
	st               map[string]any
	stN, stT         int64
	newStart         bool
	restarts         int64
	pre              map[string]any
	preOK, preErr    int64
	end              map[string]any
	recs             map[string]int64 // the arm's own records by name
	arms, armsLive   int64
	armsWaited       int64
	armMode, would   map[string]int64
	skips            map[string]int64
	skipDet          map[string]map[string]int64
	skipWaits        int64
	ends             map[string]int64
	ended, endedDump int64
	papers, lag2     int64
	byHolder         int64
	papersLive       int64
	days             map[string]*[2]int64
	saves, saveErrs  int64
	budget, budWhat  string
	budT             int64
	L                d90Live
	// the common paper's arm row (the newest paper_status)
	pa  map[string]any
	paT int64
	// refused key values (presend_live_ledger_mode ok false): all, the ones that are not the first-read hold; the last one
	refused, refusedBad int64
	refKey, refErr      string
	refT                int64
}

func (D *D52Acc) d90a(sp *d90Spec) *d90Acc {
	if D.d90 == nil {
		D.d90 = d90Arms{}
	}
	A := D.d90[sp.Kind]
	if A == nil {
		A = &d90Acc{sp: sp, recs: map[string]int64{}, armMode: map[string]int64{}, would: map[string]int64{}, skips: map[string]int64{}, skipDet: map[string]map[string]int64{},
			ends: map[string]int64{}, days: map[string]*[2]int64{},
			L: d90Live{res: map[string]int64{}, exits: map[string]int64{}, ends: map[string]int64{}}}
		D.d90[sp.Kind] = A
	}
	return A
}

// d90Decode: a record with its numbers as written (json.Number: an integer stays one, 6.0 stays 6.0).
func d90Decode(line []byte) map[string]any {
	dec := json.NewDecoder(bytes.NewReader(line))
	dec.UseNumber()
	var o map[string]any
	if dec.Decode(&o) != nil {
		return nil
	}
	return o
}

var (
	d90KindPat = []byte(`"kind":"`)
	d90OkFalse = []byte(`"ok":false`)
)

// d90KindIn: the state arm whose kind the line names (a quick look: the top-level decode decides); nil = none.
func d90KindIn(line []byte) *d90Spec {
	for b := line; ; {
		i := bytes.Index(b, d90KindPat)
		if i < 0 {
			return nil
		}
		b = b[i+len(d90KindPat):]
		if j := bytes.IndexByte(b, '"'); j > 0 && j <= 8 {
			if sp := d90ByKind[string(b[:j])]; sp != nil {
				return sp
			}
		}
	}
}

// d90Rec: the top-level fields of a T2-machinery record that this block reads.
type d90Rec struct {
	Kind   string   `json:"kind"`
	Dry    bool     `json:"dry"`
	Res    string   `json:"res"`
	Fee    float64  `json:"fee"`
	Spend  float64  `json:"spend"`
	SolIn  float64  `json:"sol_in"`
	Pnl    *float64 `json:"pnl"`
	Why    string   `json:"why"`
	Result string   `json:"result"`
}

// d90Feed: the state arms' own records (consumed: nobody else knows them); their kind's T2-machinery records and the common paper's
// status (looked at, never consumed).
func (D *D52Acc) d90Feed(ev, line []byte) bool {
	if D.d93Feed(ev, line) { // dip93 BOTH (d93both.go): the sr1_both_* records
		return true
	}
	if i := bytes.IndexByte(ev, '_'); i > 0 && i < len(ev)-1 {
		if sp := d90ByKind[string(ev[:i])]; sp != nil && sp.Sec != "" { // (dip103 SELLER: its own records are d100sl1.go's)
			D.d90Own(sp, string(ev[i+1:]), line)
			return true
		}
	}
	switch string(ev) {
	case "gate_tap_status": // dip90 part 3 (d90gate.go): consumed
		D.d90GateFeed(line)
		return true
	case "rec_slot", "rec_held", "rec_status", "rec_list", "rec_list_state", "rec_budget": // dip91 (d91rec.go): consumed
		return D.d91Feed(string(ev), line)
	case "sp1_slot", "sp1_status", "sp1_plan", "sp1_budget", "sp1_tip_lane": // dip94 (d94sp1.go), dip96: consumed
		return D.d94Feed(string(ev), line)
	case "pp1_status", "pp1_arm", "pp1_window_end", "pp1_pool", "pp1_file", "pp1_feed", "pp1_try", "pp1_land", "pp1_fill", "pp1_exit", "pp1_position", "pp1_budget": // dip95 (d95pool.go): consumed
		return D.d95Feed(string(ev), line)
	case "flag_size_status", "flag_size_state", "flag_size_budget", "flag_size_alt", "e1_exit": // dip98 (d98size.go): consumed
		return D.d98Feed(string(ev), line)
	case "sl1_status", "sl1_file", "sl1_arm", "sl1_would_fill", "sl1_slot", "sl1_skip", "sl1_live_status", "sl1_budget", "sl1_caps": // dip100, dip102 (d100sl1.go): consumed
		return D.d100Feed(string(ev), line)
	case "sl2_status", "sl2_file", "sl2_pick", "sl2_row", "sl2_would_fill", "sl2_tries", "sl2_load", "sl2_slot", "sl2_skip", "sl2_live_status", "sl2_budget", "sl2_caps": // dip111 (d111sl2.go): consumed
		return D.d111Feed(string(ev), line)
	case "sw1_status", "sw1_file", "sw1_pick", "sw1_would", "sw1_slot", "sw1_skip", "sw1_live_status", "sw1_budget", "sw1_caps", "sw1_loss_from": // dip112 (d112sw1.go): consumed
		return D.d112Feed(string(ev), line)
	case "sz1_status", "sz1_ledger", "sz1_guard", "sz1_guard_hold": // dip104 (d104sz1.go): consumed
		return D.d104Feed(string(ev), line)
	case "gbx_status", "gbx_request", "gbx_leaders", "gbx_token", "gbx_answer": // dip105 (d105gbx.go): consumed
		return D.d105Feed(string(ev), line)
	case "run_start":
		for _, A := range D.d90 {
			A.newStart = true
		}
	case "presend_live_ledger_mode": // a refused value of one of an arm's keys (looked at: CONTROL STATE's reader has the record too)
		if !bytes.Contains(line, d90OkFalse) {
			return false
		}
		var r struct {
			Ok  *bool   `json:"ok"`
			Key string  `json:"key"`
			Err string  `json:"err"`
			T   float64 `json:"t"`
		}
		if !decodeLoose(line, &r) || r.Ok == nil || *r.Ok || r.Key == "" {
			return false
		}
		k := r.Key
		if i := strings.IndexByte(k, '_'); i > 0 {
			k = k[:i]
		}
		if sp := d90ByKind[k]; sp != nil {
			A := D.d90a(sp)
			A.refused++
			if r.Err != "held" {
				A.refusedBad++
			}
			A.refKey, A.refErr, A.refT = r.Key, r.Err, int64(r.T)
		}
	case "paper_status":
		D.d95Paper(line)
		// the paper's row never makes a block by itself: only an arm that has a record of its own is looked up
		var o map[string]any
		for k, A := range D.d90 {
			if !bytes.Contains(line, []byte(`"kind":"`+k+`"`)) {
				continue
			}
			if o == nil {
				if o = d90Decode(line); o == nil {
					return false
				}
			}
			arms, _ := o["arms"].([]any)
			for _, x := range arms {
				if m := mapOf(x); m != nil && m["kind"] == k {
					t, _ := numOf(o["t"])
					A.pa, A.paT = m, int64(t)
				}
			}
		}
	case "presend_attempt", "presend_attempt_land", "presend_live_arm", "presend_live_disarm", "presend_live_fill", "presend_live_exit", "presend_live_sell_land",
		"presend_live_close", "presend_live_realized", "presend_live_late_fill", "presend_live_orphan":
		if d90KindIn(line) == nil {
			return false
		}
		var r d90Rec
		if !decodeLoose(line, &r) {
			return false
		}
		sp := d90ByKind[r.Kind] // the top-level kind decides (a nested one is something else)
		if sp == nil {
			return false
		}
		L := &D.d90a(sp).L
		switch string(ev) {
		case "presend_live_arm":
			L.arms++
		case "presend_attempt":
			if r.Dry {
				L.dry++
			} else {
				L.tries++
			}
		case "presend_attempt_land":
			L.res[orQ(r.Res)]++
			switch {
			case r.Res == "ok":
				L.lands++
			case r.Fee != 0: // a landed try that failed: its fee is paid (the model's rule for the run's failed-try fees)
				L.lands++
				L.failed++
				L.feeFailed += int64(r.Fee)
			}
		case "presend_live_disarm":
			L.ends[orQ(r.Why)]++
		case "presend_live_fill":
			L.fills++
			if r.Spend != 0 {
				L.spend += int64(r.Spend)
			} else {
				L.spend += int64(r.SolIn)
			}
		case "presend_live_exit":
			L.exits[orQ(r.Why)]++
		case "presend_live_sell_land":
			L.sells++
		case "presend_live_close":
			L.closed++
			if r.Result != "sold" {
				L.unsold++
			}
		case "presend_live_realized":
			if r.Pnl != nil {
				L.real += int64(*r.Pnl)
				L.realN++
				if *r.Pnl > 0 {
					L.wins++
				}
			}
		case "presend_live_late_fill":
			L.late++
		case "presend_live_orphan":
			L.orphan++
		}
	}
	return false
}

// d90Own: one of the arm's own records ("<kind>_<name>").
func (D *D52Acc) d90Own(sp *d90Spec, name string, line []byte) {
	A := D.d90a(sp)
	A.recs[name]++
	if A.newStart {
		A.newStart = false
		A.restarts++
	}
	o := d90Decode(line)
	if o == nil {
		return
	}
	t := int64(0)
	if x, ok := numOf(o["t"]); ok {
		t = int64(x)
	}
	isTrue := func(k string) bool { b, _ := o[k].(bool); return b }
	str := func(k string) string { s, _ := o[k].(string); return s }
	switch name {
	case "status":
		A.st, A.stN, A.stT = o, A.stN+1, t
	case "preload":
		A.pre = o
		if isTrue("ok") {
			A.preOK++
		} else {
			A.preErr++
		}
	case "arm":
		A.arms++
		if m := str("mode"); m != "" {
			A.armMode[m]++
		}
		if o["w"] != nil {
			A.armsLive++
		}
		if o["waited_ms"] != nil {
			A.armsWaited++
		}
		// what RA's / T2's arm rules would say of the window: a true flag, or a part whose would_skip is true (one level of parts)
		for k, v := range mapOf(o["would"]) {
			switch x := v.(type) {
			case bool:
				if x {
					A.would[k]++
				}
			case map[string]any:
				if ws, ok := x["would_skip"].(bool); ok {
					if ws {
						A.would[k]++
					}
					continue
				}
				for k2, v2 := range x {
					if ws, _ := mapOf(v2)["would_skip"].(bool); ws {
						A.would[k+"."+k2]++
					}
				}
			}
		}
	case "skip":
		why := orQ(str("why"))
		A.skips[why]++
		if d := str("detail"); d != "" {
			if A.skipDet[why] == nil {
				A.skipDet[why] = map[string]int64{}
			}
			A.skipDet[why][d]++
		}
		if isTrue("waits") {
			A.skipWaits++
		}
	case "window_end":
		A.ends[orQ(str("why"))]++
		A.ended++
		if p, _ := numOf(o["papers"]); p > 0 {
			A.endedDump++
		}
	case "paper":
		A.papers++
		d := A.days[pktDay(t)]
		if d == nil {
			d = &[2]int64{}
			A.days[pktDay(t)] = d
		}
		d[0]++
		if isTrue("lag2") {
			A.lag2++
			d[1]++
		}
		if isTrue("seller_is_holder") {
			A.byHolder++
		}
		if o["w"] != nil {
			A.papersLive++
		}
	case "save":
		if isTrue("ok") {
			A.saves++
		} else {
			A.saveErrs++
		}
	case "budget":
		A.budget, A.budWhat, A.budT = str("why"), str("what"), t
	}
}

// d90End: run_end's part of each arm (the engine's last word; decoded with its numbers as written).
func (D *D52Acc) d90End(o map[string]any, line []byte) {
	var raw map[string]any
	for i := range d90Specs {
		sp := &d90Specs[i]
		for _, k := range sp.EndKeys {
			for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
				if mapOf(src[k]) == nil {
					continue
				}
				if raw == nil {
					if raw = d90Decode(line); raw == nil {
						raw = o
					}
				}
				for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
					if m := mapOf(rs[k]); m != nil {
						D.d90a(sp).end = m
					}
				}
			}
		}
	}
}

// ---- the values

// d90J: a decoded value for the snapshot JSON (objects in key order; a number as the engine wrote it).
func d90J(v any) any {
	switch x := v.(type) {
	case map[string]any:
		o := &JObj{}
		for _, k := range d68Keys(x) {
			o.Set(k, d90J(x[k]))
		}
		return o
	case []any:
		out := make([]any, 0, len(x))
		for _, e := range x {
			out = append(out, d90J(e))
		}
		return out
	case json.Number:
		if !strings.ContainsAny(string(x), ".eE") {
			if i, err := strconv.ParseInt(string(x), 10, 64); err == nil {
				return i
			}
		}
		f, _ := x.Float64()
		return PyFloat(f)
	case float64:
		if x == float64(int64(x)) && x > -9e15 && x < 9e15 {
			return int64(x)
		}
		return x
	case int64, string, bool, nil:
		return x
	}
	return nil
}

// d90S: a decoded scalar as text (a number as written).
func d90S(v any) string {
	switch x := v.(type) {
	case nil:
		return "?"
	case string:
		return x
	case json.Number:
		return string(x)
	case float64:
		return strconv.FormatFloat(x, 'f', -1, 64)
	case int64:
		return strconv.FormatInt(x, 10)
	case bool:
		if x {
			return "true"
		}
		return "false"
	}
	b, _ := json.Marshal(v)
	return string(b)
}

// d90I: m[k] as a count ("?" in text / null in JSON when the record does not say it).
func d90I(m map[string]any, k string) (int64, bool) {
	x, ok := numOf(m[k])
	return int64(x), ok
}

func d90IC(m map[string]any, k string) string {
	if x, ok := d90I(m, k); ok {
		return IC(x)
	}
	return "?"
}

func d90Opt(m map[string]any, k string) any {
	if x, ok := d90I(m, k); ok {
		return x
	}
	return nil
}

type d90KV struct {
	k string
	n int64
}

// d90Sorted: a reason -> count object, the largest first (ties by name).
func d90Sorted(m map[string]any) []d90KV {
	out := make([]d90KV, 0, len(m))
	for k, v := range m {
		x, _ := numOf(v)
		out = append(out, d90KV{k, int64(x)})
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].n != out[j].n {
			return out[i].n > out[j].n
		}
		return out[i].k < out[j].k
	})
	return out
}

func d90SortedJ(kv []d90KV) *JObj {
	o := &JObj{}
	for _, x := range kv {
		o.Set(x.k, x.n)
	}
	return o
}

func d90SortedS(kv []d90KV, det map[string]map[string]int64) string {
	var ps []string
	for _, x := range kv {
		s := x.k + " " + IC(x.n)
		if d := det[x.k]; len(d) > 0 {
			s += " (" + flatCounts(d) + ")"
		}
		ps = append(ps, s)
	}
	return strings.Join(ps, ", ")
}

func d90Any(m map[string]int64) map[string]any {
	out := make(map[string]any, len(m))
	for k, v := range m {
		out[k] = float64(v)
	}
	return out
}

func d90Sum(kv []d90KV) int64 {
	var n int64
	for _, x := range kv {
		n += x.n
	}
	return n
}

// fromRecords: the status's shape counted from the arm's records (the block's source while the file has no status record).
func (A *d90Acc) fromRecords() map[string]any {
	days := map[string]any{}
	for d, x := range A.days {
		days[d] = map[string]any{"dumps": float64(x[0]), "lag2": float64(x[1])}
	}
	L := &A.L
	return map[string]any{"windows": float64(A.arms), "armed_after_waiting": float64(A.armsWaited), "not_armed": d90Any(A.skips), "ends": d90Any(A.ends),
		"paper": map[string]any{"dumps": float64(A.papers), "lag2": float64(A.lag2), "by_holder": float64(A.byHolder), "days": days},
		"live": map[string]any{"arms": float64(L.arms), "tries": float64(L.tries), "lands": float64(L.lands), "failed": float64(L.failed), "fee_failed": float64(L.feeFailed),
			"fills": float64(L.fills), "exits": d90Any(L.exits), "closed": float64(L.closed), "unsold": float64(L.unsold), "realized": float64(L.real),
			"realized_n": float64(L.realN), "ends": d90Any(L.ends)}}
}

// d90Shared: the status record's fields the block places itself; any other top-level field (SEER's model / threshold) goes on the
// "status, more" line as it comes.
var d90Shared = map[string]bool{"ev": true, "name": true, "mode": true, "held": true, "budget": true, "preload": true, "ledger": true, "core": true, "windows": true, "open": true,
	"waiting": true, "armed_after_waiting": true, "not_armed": true, "ends": true, "paper": true, "live": true, "notes": true, "saves": true, "save_errs": true, "speed_us": true,
	"keys": true, "t": true, "ctl_changes": true, "ctl_errors": true}

// secD90: one state arm's block (nil: the file has no record of the arm).
func (D *D52Acc) secD90(sp *d90Spec) *D43Section {
	A := D.d90[sp.Kind]
	_, keyed := D.ctl[sp.Kind]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d90a(sp)
	}
	s := &D43Section{Key: sp.Sec, Title: sp.Name + " (" + sp.Tick + "; " + sp.Rule + ")", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	pre := sp.Kind + "_"
	// THE SOURCE: the last status; run_end's part over it (the engine's last word: every window ended); the records without either
	S, src := map[string]any{}, "records"
	if A.st != nil {
		src = "status"
		for k, v := range A.st {
			S[k] = v
		}
	}
	if A.end != nil {
		src = "run_end"
		for k, v := range A.end {
			if a, b := mapOf(S[k]), mapOf(v); a != nil && b != nil { // one level: the status's part keeps the fields run_end's lacks
				m := make(map[string]any, len(a)+len(b))
				for k2, v2 := range a {
					m[k2] = v2
				}
				for k2, v2 := range b {
					m[k2] = v2
				}
				S[k] = m
			} else {
				S[k] = v
			}
		}
		S["open"], S["waiting"] = json.Number("0"), json.Number("0")
	}
	if src == "records" {
		S = A.fromRecords()
	}
	keys := mapOf(S["keys"])
	key := func(suf string) (string, bool) {
		if v, ok := keys[pre+suf]; ok && v != nil {
			return d90S(v), true
		}
		if c, ok := D.ctl[pre+suf]; ok && c.Val != "" && c.Val != "null" {
			return c.Val, true
		}
		if d, ok := d90Defs[suf]; ok {
			return d, true
		}
		return "", false
	}
	// the mode: the newer of the control file's and the minute status's (a budget / a hold is the status's), run_end last
	mode, mt := "?", int64(0) // "?": nothing in the file says it (the engine writes the key's record before anything else of the arm)
	if c, ok := D.ctl[sp.Kind]; ok && c.Val != "" {
		mode, mt = c.Val, c.T
	}
	if m, ok := A.st["mode"].(string); ok && m != "" && A.stT >= mt {
		mode = m
	}
	if m, ok := A.end["mode"].(string); ok && m != "" {
		mode = m
	}
	held, _ := S["held"].(bool)
	budget, _ := S["budget"].(string)
	if budget == "" && A.budget != "" && A.end == nil && A.budT > A.stT { // a budget record newer than the last status (the next status says it)
		budget = A.budget
		if c, ok := D.ctl[sp.Kind]; ok && c.T > A.budT+1 && c.Val != "log" { // the key was written again after it: no longer held
			budget = ""
		}
	}
	// ---- line 1: the mode, the ledger, the preload
	l := sp.Name + " " + upper(mode)
	if held {
		l += " (live HELD at log: write \"log\", then \"live\")"
		s.Tones[0] = "warn"
	}
	if budget != "" {
		l += " BUDGET " + budget
		if A.budWhat != "" && A.budget == budget {
			l += " (" + A.budWhat + ")"
		}
		l += ": back to LOG"
		s.Tones[0] = "warn"
	}
	led := mapOf(S["ledger"])
	switch {
	case sp.NoLedger && src != "records":
	case led != nil:
		l += sep + "ledger: wallets " + d90IC(led, "wallets") + ", events " + d90IC(led, "events") + ", GOOD wallets " + d90IC(led, "good")
		if _, ok := led["pending"]; ok {
			l += ", pending " + d90IC(led, "pending")
		}
	case src != "records" && mode != "off":
		l += sep + "LEDGER loading: nothing runs yet"
		s.Tones[0] = "warn"
	case src != "records":
		l += sep + "no ledger (off)"
	default:
		l += sep + "no status record yet"
	}
	pl := A.pre
	if pl == nil {
		pl = mapOf(S["preload"])
	}
	switch {
	case sp.NoLedger:
	case pl == nil:
		if mode != "off" {
			l += sep + "preload not read yet"
		}
	case pl["ok"] != true:
		e, _ := pl["err"].(string)
		l += sep + "preload FAILED (" + e + ")"
		if iu, _ := pl["in_use"].(bool); iu {
			l += ": the ledger in memory stays"
		} else {
			l += ": an EMPTY ledger"
			s.Tones[0] = "warn"
		}
	default:
		l += sep + "preload OK: wallets " + d90IC(pl, "wallets") + ", events " + d90IC(pl, "events") + ", good " + d90IC(pl, "good") + ", slot " + d90IC(pl, "slot")
	}
	s.Lines = append(s.Lines, l)
	if A.refused > 0 {
		if A.refusedBad > 0 {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, "  REFUSED key values "+IC(A.refused)+" (the old value stays; last "+T12(float64(A.refT), true)+" PKT "+A.refKey+": "+A.refErr+")")
	}
	// ---- the windows
	core := mapOf(S["core"])
	na := d90Sorted(mapOf(S["not_armed"]))
	l = "  windows opened " + d90IC(S, "windows") + " (open " + d90IC(S, "open") + ", waiting " + d90IC(S, "waiting") + ", armed after waiting " + d90IC(S, "armed_after_waiting") + ")"
	if sp.NoLedger {
		l = "  windows (runs of ON slots) " + d90IC(S, "windows") + " (open " + d90IC(S, "open") + ")"
		if core != nil {
			l += sep + "ON slots " + d90IC(core, "on") + ", used " + d90IC(core, "used") + " on " + d90IC(core, "tokens") + " tokens, over the slot cap " + d90IC(core, "full") +
				sep + "slots without a usable list / tap " + d90IC(core, "list_open_slots")
			if n, _ := d90I(core, "list_open_slots"); n > 0 && n*20 > func() int64 { x, _ := d90I(core, "slots"); return x }() {
				s.Tones[len(s.Lines)] = "warn"
			}
		}
	} else if core != nil {
		l += sep + "tokens " + d90IC(core, "tokens") + ", dumps seen " + d90IC(core, "events") + ", states " + d90IC(core, "states") + " (ON " + d90IC(core, "on") + "), candidates " +
			d90IC(core, "cands")
	}
	s.Lines = append(s.Lines, l)
	l = "  NOT ARMED " + IC(d90Sum(na))
	if len(na) > 0 {
		l += ": " + d90SortedS(na, A.skipDet)
	}
	if A.skipWaits > 0 {
		l += sep + "skip records whose state keeps waiting " + IC(A.skipWaits)
	}
	s.Lines = append(s.Lines, l)
	en := d90Sorted(mapOf(S["ends"]))
	l = "  window ends " + IC(d90Sum(en))
	if len(en) > 0 {
		l += ": " + d90SortedS(en, nil)
	}
	if A.ended > 0 && !sp.NoLedger {
		l += sep + "ended windows with a dump >= the limit: " + IC(A.endedDump) + " of " + IC(A.ended) + " (" + d68PctF(float64(A.endedDump), float64(A.ended)) + ")"
	}
	s.Lines = append(s.Lines, l)
	if len(A.would) > 0 {
		s.Lines = append(s.Lines, "  RA's / T2's arm rules on the "+IC(A.arms)+" windows (log only, none sits in front): would skip "+flatCounts(A.would))
	}
	// ---- the paper: the arm's own dump count, the common paper's row
	pp := mapOf(S["paper"])
	l = "  PAPER dumps >= the limit inside windows " + d90IC(pp, "dumps") + " (lag-2 " + d90IC(pp, "lag2") + ", by the holder " + d90IC(pp, "by_holder") + ")"
	if days := mapOf(pp["days"]); len(days) > 0 {
		var ds []string
		for _, d := range d68Keys(days) {
			x := mapOf(days[d])
			ds = append(ds, d+" dumps "+d90IC(x, "dumps")+" lag-2 "+d90IC(x, "lag2"))
		}
		l += sep + "by PKT day: " + strings.Join(ds, " | ")
	}
	if !sp.NoLedger {
		s.Lines = append(s.Lines, l)
	}
	var paJ any
	switch pa := A.pa; {
	case pa == nil:
		s.Lines = append(s.Lines, "  PAPER ARM: the common paper has no row of kind \""+sp.Kind+"\" yet (expected fills not known)")
	case pa["trust"] == "unsupported":
		w, _ := pa["why"].(string)
		s.Lines = append(s.Lines, "  PAPER ARM: not supported by the common paper ("+w+"), windows "+d90IC(pa, "windows"))
		paJ = d90J(pa)
	default:
		wf, _ := numOf(pa["would_fills"])
		pf, _ := numOf(pa["paper_fills"])
		ps, _ := numOf(pa["paper_sol"])
		sg, _ := numOf(pa["sigma_sol"])
		pm, _ := pa["mode"].(string)
		tr, _ := pa["trust"].(string)
		l = "  PAPER ARM (the common paper, " + upper(orQ(pm)) + ", trust " + orQ(tr) + "): windows " + d90IC(pa, "windows") + sep + "EXPECTED FILLS " + F(wf+pf, 1)
		if pf != 0 {
			l += " (would-windows " + F(wf, 1) + " + the live windows' paper " + F(pf, 1) + ")"
		}
		l += sep + "PAPER P&L " + solU(ps, 4) + " ±" + F(sg, 4)
		if wf+pf > 0 {
			l += " = " + solU(ps/(wf+pf), 4) + " per expected fill"
		}
		if lv, ok := numOf(pa["live_sol"]); ok {
			l += sep + "its live side: fills " + d90IC(pa, "fills") + ", " + solU(lv, 4) + " (paired " + d90IC(pa, "paired") + ")"
		}
		if c, _ := d90I(pa, "capped"); c > 0 {
			l += sep + "capped windows " + IC(c)
		}
		s.Lines = append(s.Lines, l)
		paJ = (&JObj{}).Set("windows", d90Opt(pa, "windows")).Set("would_fills", PyFloat(wf)).Set("paper_fills", PyFloat(pf)).Set("expected_fills", PyFloat(wf+pf)).
			Set("paper_sol", PyFloat(ps)).Set("sigma_sol", PyFloat(sg)).Set("fills", d90Opt(pa, "fills")).Set("live_sol", d90J(pa["live_sol"])).Set("paired", d90Opt(pa, "paired")).
			Set("capped", d90Opt(pa, "capped")).Set("mode", optStr(pm)).Set("trust", optStr(tr)).Set("t", A.paT)
	}
	// ---- live and the budgets
	lv := mapOf(S["live"])
	L := &A.L
	fills, _ := d90I(lv, "fills")
	feeF, _ := d90I(lv, "fee_failed")
	real, _ := d90I(lv, "realized")
	arms, _ := d90I(lv, "arms")
	tries, _ := d90I(lv, "tries")
	lna := d90Sorted(mapOf(lv["not_armed"]))
	anyLive := mode == "live" || arms > 0 || tries > 0 || fills > 0 || L.arms > 0 || L.tries > 0 || L.fills > 0 || L.realN > 0
	maxF, _ := key("max_fills")
	feeCap, _ := key("fee_cap")
	lossCap, _ := key("loss_cap")
	bud := "fills " + IC(fills) + " / " + maxF + sep + "failed-try fees " + F(float64(feeF)/LAM, 6) + " / " + feeCap + " " + unitS() + sep + "realized " + lamU(real, 4) + " vs loss cap " +
		lossCap + " " + unitS()
	if anyLive {
		l = "  LIVE: arms " + IC(arms) + " (open " + d90IC(lv, "open") + ", armed after waiting " + d90IC(lv, "armed_after_waiting")
		if len(lna) > 0 {
			l += "; not armed " + d90SortedS(lna, nil)
		}
		l += ")" + sep + "tries " + IC(tries) + ", landed " + d90IC(lv, "lands") + ", failed " + d90IC(lv, "failed") + sep + "fills " + IC(fills) + ", closed " + d90IC(lv, "closed") +
			" (unsold " + d90IC(lv, "unsold") + ")" + sep + "failed-try fees " + F(float64(feeF)/LAM, 6) + " " + unitS() + sep + "REALIZED " + lamU(real, 4) + " (" + d90IC(lv, "realized_n") + ")"
		if ex := d90Sorted(mapOf(lv["exits"])); len(ex) > 0 {
			l += sep + "exits " + d90SortedS(ex, nil)
		}
		if le := d90Sorted(mapOf(lv["ends"])); len(le) > 0 {
			l += sep + "live window ends " + d90SortedS(le, nil)
		}
		s.Lines = append(s.Lines, l)
		s.Lines = append(s.Lines, "  budgets: "+bud)
		if L.arms > 0 || L.tries > 0 || L.fills > 0 || L.realN > 0 {
			l = "  the file's \"kind\": \"" + sp.Kind + "\" records (whole file, to the newest record): arms " + IC(L.arms) + sep + "tries " + IC(L.tries)
			if len(L.res) > 0 {
				l += ", landings " + flatCounts(L.res)
			}
			l += sep + "fills " + IC(L.fills) + " (spend " + F(float64(L.spend)/LAM, 4) + " " + unitS() + "), closed " + IC(L.closed) + sep + "failed-try fees " +
				F(float64(L.feeFailed)/LAM, 6) + " " + unitS() + " (" + IC(L.failed) + ")" + sep + "realized " + lamU(L.real, 4) + " (" + IC(L.realN) + ", " + IC(L.wins) + " W)"
			if L.late > 0 || L.orphan > 0 {
				l += sep + "late fills " + IC(L.late) + ", orphans " + IC(L.orphan)
			}
			s.Lines = append(s.Lines, l)
		}
	} else {
		s.Lines = append(s.Lines, "  LIVE: no live window (would-windows and paper only, nothing sent)"+sep+"budgets when live: "+bud)
	}
	// ---- the keys, the added work, the ledger's notes and saves
	if len(keys) > 0 {
		var ks []string
		for _, k := range d68Keys(keys) {
			if v := keys[k]; v != nil && k != sp.Kind {
				ks = append(ks, strings.TrimPrefix(k, pre)+" "+d90S(v))
			}
		}
		s.Lines = append(s.Lines, "  keys ("+pre+"...): "+strings.Join(ks, ", "))
	}
	l = ""
	if su := mapOf(S["speed_us"]); su != nil {
		l = "added work p50 / p99: " + d90S(su["tx_p50"]) + " / " + d90S(su["tx_p99"]) + " us per tx, " + d90S(su["slot_end_p50"]) + " / " + d90S(su["slot_end_p99"]) + " us per slot end"
	}
	if _, ok := S["saves"]; ok {
		if l != "" {
			l += sep
		}
		l += "ledger saves " + d90IC(S, "saves") + " (errors " + d90IC(S, "save_errs") + ")"
		if e, _ := d90I(S, "save_errs"); e > 0 {
			s.Tones[len(s.Lines)] = "warn"
		}
	}
	if nt := mapOf(S["notes"]); nt != nil {
		if l != "" {
			l += sep
		}
		l += "the ledger's notes on T2 arms " + d90IC(nt, "t2") + ", re-arm arms " + d90IC(nt, "ra") + ", RA size tier used " + d90IC(nt, "ra_mult")
	}
	if l != "" {
		s.Lines = append(s.Lines, "  "+l)
	}
	more := map[string]any{}
	for k, v := range A.st {
		if !d90Shared[k] {
			more[k] = v
		}
	}
	if len(more) > 0 {
		s.Lines = append(s.Lines, "  status, more: "+joinS(d90Flat(more, ""), ", "))
	}
	// ---- where the numbers are from
	switch src {
	case "run_end":
		l = "  source: run_end's part (the engine's last word)"
		if A.stN > 0 {
			l += " over the last " + sp.Kind + "_status of " + IC(A.stN) + " (" + T12(float64(A.stT), true) + " PKT)"
		}
	case "status":
		l = "  source: the last " + sp.Kind + "_status of " + IC(A.stN) + " (" + T12(float64(A.stT), true) + " PKT; the engine writes one a minute)"
	default:
		l = "  source: no " + sp.Kind + "_status record yet: counted from the arm's records"
	}
	if A.restarts > 0 {
		l += sep + "the file has records of the arm from " + IC(A.restarts+1) + " engine starts: the status counts the last start only (the records line: the whole file)"
	}
	s.Lines = append(s.Lines, l)
	if len(A.end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end "+sp.EndKeys[0]+": "+joinS(d90Flat(A.end, ""), ", "))
	}
	// ---- the JSON
	numKey := func(suf string) any {
		v, ok := key(suf)
		if !ok {
			return nil
		}
		return d90J(json.Number(v))
	}
	days := &JObj{}
	if dm := mapOf(pp["days"]); dm != nil {
		days = d90J(dm).(*JObj)
	}
	recs := &JObj{}
	for _, k := range d68Keys(A.recs) {
		recs.Set(k, A.recs[k])
	}
	var stT any
	if A.stN > 0 {
		stT = A.stT
	}
	var plJ any
	if pl != nil { // the record's own fields without its envelope
		m := make(map[string]any, len(pl))
		for k, v := range pl {
			if k != "ev" && k != "name" {
				m[k] = v
			}
		}
		plJ = d90J(m)
	}
	J.Set("name", sp.Name).Set("kind", sp.Kind).Set("mode", mode).Set("held", held).Set("budget", optStr(budget)).Set("source", src).Set("status_n", A.stN).Set("status_t", stT).
		Set("preload", plJ).Set("ledger", d90J(led)).Set("core", d90J(core)).
		Set("windows", d90Opt(S, "windows")).Set("open", d90Opt(S, "open")).Set("waiting", d90Opt(S, "waiting")).Set("armed_after_waiting", d90Opt(S, "armed_after_waiting")).
		Set("not_armed", d90SortedJ(na)).Set("ends", d90SortedJ(en)).
		Set("paper", (&JObj{}).Set("dumps", d90Opt(pp, "dumps")).Set("lag2", d90Opt(pp, "lag2")).Set("by_holder", d90Opt(pp, "by_holder")).Set("days", days)).
		Set("paper_arm", paJ).Set("live", d90J(lv)).
		Set("budgets", (&JObj{}).Set("fills", (&JObj{}).Set("used", fills).Set("limit", numKey("max_fills"))).
			Set("fee", (&JObj{}).Set("used", feeF).Set("cap_sol", numKey("fee_cap"))).Set("loss", (&JObj{}).Set("realized", real).Set("cap_sol", numKey("loss_cap")))).
		Set("keys", d90J(keys)).Set("speed_us", d90J(mapOf(S["speed_us"]))).Set("notes", d90J(mapOf(S["notes"]))).Set("saves", d90Opt(S, "saves")).Set("save_errs", d90Opt(S, "save_errs")).
		Set("status_more", d90J(more)).Set("refused", A.refused).Set("refused_last", optStr(A.refKey)).
		Set("records", (&JObj{}).Set("own", recs).Set("windows", A.arms).Set("windows_live", A.armsLive).Set("armed_after_waiting", A.armsWaited).
			Set("not_armed", d90SortedJ(d90Sorted(d90Any(A.skips)))).Set("ends", d90SortedJ(d90Sorted(d90Any(A.ends)))).Set("ended", A.ended).Set("ended_with_dump", A.endedDump).
			Set("would", d90SortedJ(d90Sorted(d90Any(A.would)))).
			Set("paper", (&JObj{}).Set("dumps", A.papers).Set("lag2", A.lag2).Set("by_holder", A.byHolder).Set("in_live_windows", A.papersLive)).
			Set("preload_ok", A.preOK).Set("preload_err", A.preErr).Set("saves", A.saves).Set("save_errs", A.saveErrs).
			Set("live", (&JObj{}).Set("arms", L.arms).Set("tries", L.tries).Set("dry", L.dry).Set("landings", d90SortedJ(d90Sorted(d90Any(L.res)))).Set("lands", L.lands).
				Set("failed", L.failed).Set("fee_failed", L.feeFailed).Set("fills", L.fills).Set("spend", L.spend).Set("exits", d90SortedJ(d90Sorted(d90Any(L.exits)))).
				Set("sells", L.sells).Set("closed", L.closed).Set("unsold", L.unsold).Set("realized", L.real).Set("realized_n", L.realN).Set("wins", L.wins).
				Set("ends", d90SortedJ(d90Sorted(d90Any(L.ends)))).Set("late_fills", L.late).Set("orphans", L.orphan)).
			Set("engine_starts", A.restarts+1))
	return s
}

// d90Flat: flatKV for records decoded with their numbers as written.
func d90Flat(m map[string]any, pre string) []string {
	var out []string
	for _, k := range d68Keys(m) {
		switch x := m[k].(type) {
		case map[string]any:
			if pre == "" {
				out = append(out, d90Flat(x, k+".")...)
			}
		case []any:
			out = append(out, pre+k+" ["+IC(int64(len(x)))+"]")
		case nil:
		default:
			out = append(out, pre+k+" "+d90S(x))
		}
	}
	return out
}
