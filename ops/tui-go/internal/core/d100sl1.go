// dip100: THE SELLER ARM block (the engine's ps100_sl1.rs): two frozen models name the large holder who sells in slot s; the arm scores and logs only.
//
// Records (all consumed here: nobody else knows them): sl1_status each minute (its numbers), sl1_file (a start file loaded / refused / written, a
// hole in the stream, a dead thread), sl1_arm (a coin-slot a model arms), sl1_would_fill (what a buy there would have paid). run_end's
// "dip100_seller" is the last word. Its paper P&L never enters the run total. A journal without any of them = no block, no JSON key:
// dipmon-go-98's output.
//
// dip103 (dipmon-go-103): THE SENDING PART (ps101_sl1live.rs). The first line says the mode that really runs: LIVE, LOG, or LOG with the live HELD
// and why. Once it was live: sl1_live_status each minute (its caps, fills, fees, realized money, what was left out), sl1_slot / sl1_skip (a coin-slot
// taken / left out), sl1_caps (what an earlier engine start had used), sl1_budget (a cap reached: back to log). Its real tries, fills and results are
// the "kind": "sl1" records (the kind tables; part of the RUN P&L like every arm's).
package core

import (
	"math"
	"strconv"
	"strings"
)

// d100Spec: SELLER's name in the kind tables and its refused key values; its block is this file's (no Sec: d90arm.go leaves its records alone).
var d100Spec = d90Spec{Kind: "sl1", Tick: "SL1", Name: "SELLER"}

func init() {
	d90ByKind["sl1"], kindNames["sl1"], kindTags["sl1"] = &d100Spec, d100Spec.Name, d100Spec.Tick
	for k, n := range map[string]string{"sl1_model": "SELLER YOUNG model", "sl1_model2": "SELLER N89 model", "sl1_state": "SELLER YOUNG state", "sl1_state2": "SELLER N89 state", "sl1_save": "SELLER saves to"} {
		ctlNames[k], d90Paths[k] = n, true
	}
}

// d100Said: what one record says of the mode that runs
type d100Said struct {
	t    int64
	live bool
	held bool
	why  string
	cap  bool // a cap was reached (its two records come a moment apart)
}

type d100Acc struct {
	key        string // the arm's control key ("sl1"; dip111: SELLER2's "sl2": only the sending part's records and lines)
	st, end    map[string]any
	nSt        int64
	bad        map[string]string // a file's / the thread's last trouble ("" = loaded)
	young, n89 map[string]any    // the last "loaded" records
	nArm       int64             // coin-slots both models armed (whole file)
	nHole      int64
	hole       string
	saveBad    string
	fills      []map[string]any // the last counted paper fills
	lst, caps  map[string]any   // dip103: the last sl1_live_status, the last sl1_caps
	said       d100Said         // the newest word of its own records on the mode
	nSlot      int64            // coin-slots it tried
	skips      map[string]int64
}

// d100Say: a record's word on the mode, the newest counts
func (A *d100Acc) say(o map[string]any, x d100Said) {
	t, _ := numOf(o["t"])
	if x.t = int64(t); x.t >= A.said.t {
		A.said = x
	}
}

func d100B(o map[string]any, k string) bool { b, _ := o[k].(bool); return b }

func (D *D52Acc) d100() *d100Acc {
	if D.d100s == nil {
		D.d100s = &d100Acc{key: "sl1", bad: map[string]string{}}
	}
	return D.d100s
}

// fed: one record of the sending part ("live_status", "budget", "caps", "slot", "skip")
func (A *d100Acc) fed(what string, line []byte) {
	if what == "slot" {
		A.nSlot++
		return
	}
	o := d90Decode(line)
	if o == nil {
		return
	}
	switch what {
	case "live_status":
		A.lst = o
		x := d100Said{live: d100B(o, "on"), held: d100B(o, "held"), why: d90S(o["why"])}
		if o["why"] == nil {
			x.why = d90S(o["budget"])
		}
		A.say(o, x)
	case "budget":
		A.say(o, d100Said{held: true, why: d90S(o["what"]), cap: true})
	case "caps":
		A.caps = o
	case "skip":
		if A.skips == nil {
			A.skips = map[string]int64{}
		}
		A.skips[orQ(d90S(o["why"]))]++
	}
}

func (D *D52Acc) d100Feed(ev string, line []byte) bool {
	switch ev {
	case "sl1_status":
		if o := d90Decode(line); o != nil {
			A := D.d100()
			A.st = o
			A.nSt++
			// (dip102's minute status said "log" always: while it was live its live status is the word)
			if m := d90S(o["mode"]); o["held"] != nil || m != "log" || A.lst == nil || A.lst["limits"] != nil {
				A.say(o, d100Said{live: m == "live", held: d100B(o, "held"), why: d90S(o["why"])})
			}
		}
	case "sl1_live_status", "sl1_budget", "sl1_caps", "sl1_slot", "sl1_skip":
		D.d100().fed(ev[4:], line)
	case "sl1_arm":
		A := D.d100()
		if strings.Contains(string(line), `"agree":true`) {
			A.nArm++
		}
	case "sl1_would_fill":
		A := D.d100()
		if o := d90Decode(line); o != nil {
			agree, _ := o["agree"].(bool)
			counted, _ := o["counted"].(bool)
			if agree && counted && mapOf(mapOf(o["chain"])["at"]) != nil {
				if A.fills = append(A.fills, o); len(A.fills) > 5 {
					A.fills = A.fills[1:]
				}
			}
		}
	case "sl1_file":
		o := d90Decode(line)
		if o == nil {
			return true
		}
		A := D.d100()
		ok, _ := o["ok"].(bool)
		switch what := d90S(o["what"]); {
		case what == "hole":
			A.nHole++
			A.hole = d90S(o["why"]) + " at slot " + d90IC(o, "slot")
		case what == "saved":
			A.saveBad = ""
			if !ok {
				A.saveBad = d90S(o["err"])
			}
		case ok && what == "young":
			A.young = o
			delete(A.bad, "model")
			delete(A.bad, "state")
		case ok && what == "n89":
			A.n89 = o
			delete(A.bad, "model2")
			delete(A.bad, "state2")
		case !ok:
			why := d90S(o["err"])
			if o["err"] == nil {
				why = "" // "thread died"
			}
			A.bad[what] = why
		}
	default:
		return false
	}
	return true
}

// d100End: run_end's "dip100_seller" (at the top level or under "presend_live")
func (D *D52Acc) d100End(o map[string]any, line []byte) {
	if mapOf(o["dip100_seller"]) == nil && mapOf(mapOf(o["presend_live"])["dip100_seller"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip100_seller"]); m != nil {
			D.d100().end = m
		}
	}
}

func (D *D52Acc) secD100Seller() *D43Section {
	A := D.d100s
	if A == nil {
		return nil
	}
	S, src := A.st, "the last sl1_status"
	if A.end != nil && A.end["closed"] != nil {
		S, src = A.end, "run_end"
	}
	live, held, heldWhy, hot := A.mode(D)
	ttl := "PAPER only, never part of the run total"
	if hot {
		ttl = "its PAPER is never part of the run total, its live fills are"
	}
	s := &D43Section{Key: "d100seller", Title: "SELLER (dip100 sl1: buys right behind a large holder's sale that two models see coming; " + ttl + ")", JSON: &JObj{}, Tones: map[int]string{}}
	add := func(warn bool, l string) {
		if warn {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, l)
	}
	sep := " " + G.Sep + " "
	for _, k := range d68Keys(func() map[string]any {
		m := map[string]any{}
		for k := range A.bad {
			m[k] = nil
		}
		return m
	}()) {
		switch why := A.bad[k]; {
		case why == "":
			add(true, "  "+strings.ToUpper(k)+": the arm is off for this run")
		case k == "model" || k == "state":
			add(true, "  "+k+" NOT LOADED, nothing is scored: "+why)
		case k == "model2" || k == "state2":
			add(true, "  "+k+" NOT LOADED, nothing agrees: "+why)
		default:
			add(true, "  "+k+": "+why)
		}
	}
	if A.saveBad != "" {
		add(true, "  its records were NOT WRITTEN: "+A.saveBad)
	}
	if S == nil {
		m := "LOG"
		if live {
			m = "LIVE"
		} else if held {
			m = "LOG, live HELD: " + heldWhy
		}
		add(held, m+sep+"no status record yet")
		A.live(D, add, live, hot, s)
		return s
	}
	y, n, ar, tr, pa := mapOf(S["young"]), mapOf(S["n89"]), mapOf(S["arms"]), mapOf(S["tries"]), mapOf(S["paper"])
	num := func(m map[string]any, k string) int64 { x, _ := d90I(m, k); return x }
	mode := strings.ToUpper(d90S(S["mode"]))
	if live {
		mode = "LIVE"
		if d100B(A.lst, "dry") {
			mode = "LIVE IN A DRY RUN (nothing is sent)"
		}
	} else if mode != "OFF" {
		mode = "LOG"
	}
	age := func(o map[string]any) string {
		if o == nil {
			return ""
		}
		return ", " + d90S(o["gap_h"]) + " h old at its start"
	}
	switch {
	case y == nil:
		add(true, mode+sep+"NO START FILES: nothing is scored")
	case n == nil:
		add(true, mode+sep+"YOUNG "+d90IC(y, "wallets")+" wallets"+age(A.young)+sep+"N89 NOT LOADED: nothing agrees")
	default:
		add(false, mode+sep+"both models"+sep+"YOUNG "+d90IC(y, "wallets")+" wallets"+age(A.young)+", N89 "+d90IC(n, "wallets")+age(A.n89))
	}
	if held {
		add(true, "  live HELD: "+heldWhy)
	}
	A.live(D, add, live, hot, s)
	cl := num(S, "closed")
	per := func(x int64) string {
		if cl == 0 {
			return "?"
		}
		return F(float64(x)/float64(cl), 2)
	}
	pct := func(a, b int64) string {
		if b == 0 {
			return "-"
		}
		return F(100*float64(a)/float64(b), 1) + " %"
	}
	if ar != nil {
		ag, nb := num(ar, "agree"), num(ar, "no_balance_both")
		add(ag >= 50 && nb*5 > ag, "  slots "+IC(cl)+sep+"coin-slots scored "+d90IC(ar, "coin_slots")+" ("+per(num(ar, "coin_slots"))+" a slot)"+sep+"armed YOUNG "+d90IC(ar, "young")+", N89 "+d90IC(ar, "n89")+", BOTH "+IC(ag)+" (same holder "+d90IC(ar, "same")+")"+sep+"his balance unknown for "+IC(nb)+" of them ("+pct(nb, ag)+")")
	}
	dr := num(S, "tap_drop") + num(tr, "feed_dropped")
	fo := num(S, "forced")
	add(dr > 0 || num(S, "holes") > 0 || fo*50 > cl, "  stream: trades "+d90IC(S, "trades")+sep+"tries of others "+d90IC(tr, "counted")+" ("+per(num(tr, "counted"))+" a slot)"+sep+"dropped "+IC(dr)+", holes "+d90IC(S, "holes")+func() string {
		if A.nHole > 0 {
			return " (last: " + A.hole + ")"
		}
		return ""
	}()+sep+"slots closed by our clock "+IC(fo)+", picks too late "+d90IC(ar, "late"))
	if us := mapOf(S["us"]); us != nil {
		add(false, "  p50 / p99: a slot is over "+d95Pair(S, "ms_after_slot", 0)+" ms after the next one began"+sep+"both models "+d95Pair(us, "slot", 0)+" us a slot (longest "+func() string { x, _ := numOf(us["slot_max"]); return F(x, 0) }()+")"+sep+"own thread")
	}
	if pa != nil {
		a, _ := numOf(pa["net"])
		b, _ := numOf(pa["net_cautious"])
		fe, _ := numOf(pa["fees"])
		add(false, "  PAPER: tried "+d90IC(pa, "slots")+" slots, "+d90IC(pa, "fills")+" fills ("+d90IC(pa, "wins")+" won, "+d90IC(pa, "early")+" early), net "+solU(a, 4)+" / cautious "+solU(b, 4)+", of it failed tries -"+F(fe, 4))
	}
	for _, o := range A.fills {
		m := d90S(o["mint"])
		if len(m) > 6 {
			m = m[:6]
		}
		p, _ := numOf(o["plain"])
		c, _ := numOf(o["cautious"])
		add(false, "  paper fill slot "+d90IC(o, "slot")+" "+m+": "+solU(p, 4)+" / "+solU(c, 4))
	}
	add(false, "  source: "+src+" of "+IC(A.nSt)+" status records")
	for _, k := range d68Keys(S) {
		if k == "ev" || k == "t" {
			continue
		}
		s.JSON.Set(k, d90J(S[k]))
	}
	s.JSON.Set("agree_whole_file", A.nArm)
	if hot || held {
		s.JSON.Set("mode_now", map[bool]string{true: "live", false: "log"}[live]).Set("live_held", held).Set("held_why", heldWhy)
	}
	s.JSON.Set("source", src)
	return s
}

// mode: the mode that really runs now (the newest word: the control file's change, its own minute status, a cap, a refused "live"), whether a live is
// held and why; hot: it was live in this file, or an earlier engine start of the run was
func (A *d100Acc) mode(D *D52Acc) (live, held bool, why string, hot bool) {
	const near = int64(1e9) // a refusal / a cap and the mode change it makes are written one after the other
	x := A.said
	if c, ok := D.ctl[A.key]; ok && c.T > x.t && !(x.cap && c.Val == "log" && c.T-x.t < near) {
		x = d100Said{t: c.T, live: c.Val == "live"}
	}
	if B := D.d90[A.key]; B != nil && B.refKey == A.key && !x.cap && B.refT+near > x.t {
		x = d100Said{t: B.refT, held: true, why: B.refErr}
	}
	if A.end != nil {
		if L := mapOf(A.end["live"]); L != nil {
			x = d100Said{live: d100B(L, "on"), held: d100B(L, "held"), why: d90S(L["why"])}
			if L["why"] == nil {
				x.why = d90S(L["budget"])
			}
		} else if m := d90S(A.end["mode"]); m != "" {
			x.live = m == "live"
		}
	}
	if x.live {
		x.held = false
	}
	return x.live, x.held, x.why, x.live || A.lst != nil || A.caps != nil || A.nSlot > 0
}

// d110None: a cap of SELLER's that is "off" (dip110): more than any count
const d110None = int64(math.MaxInt64)

// d110J: a cap in the JSON: its number, or "off" as the engine says it
func d110J(x int64) any {
	if x == d110None {
		return "off"
	}
	return x
}

// live: what the sending part did (nothing before it was live once)
func (A *d100Acc) live(D *D52Acc, add func(bool, string), live, hot bool, s *D43Section) {
	if !hot {
		return
	}
	sep := " " + G.Sep + " "
	S, src := A.lst, "minute status"
	if L := mapOf(A.end["live"]); L != nil {
		S, src = L, "run_end"
	}
	n := func(m map[string]any, k string) int64 { v, _ := d90I(m, k); return v }
	sol := func(x int64) string { return F(float64(x)/1e9, 4) }
	c := mapOf(S["caps"])
	if c == nil {
		c, src = A.caps, "its caps file at the start"
	}
	// the caps in force: the status says them (dip103), else the control file, else the engine's defaults. dip110: "off" = no such cap (d110None: no count reaches it)
	lim := mapOf(S["limits"])
	get := func(k, key string, d float64) int64 {
		if lim != nil {
			if lim[k] == "off" {
				return d110None
			}
			return n(lim, k)
		}
		if v, ok := D.ctl[key]; ok {
			if v.Val == "off" {
				return d110None
			}
			if x, err := strconv.ParseFloat(v.Val, 64); err == nil {
				d = x
			}
		}
		if k == "fills" {
			return int64(d)
		}
		return int64(d*1e9 + 0.5)
	}
	kf, ke, kl := "_max_fills", "_fee_cap", "_loss_cap"
	if A.key == "sw1" { // (dip112: SWEEP's own names)
		kf, ke, kl = "_buys", "_fees", "_loss"
	}
	nf, fee, loss, size := get("fills", A.key+kf, 60), get("fees", A.key+ke, 0.30), get("loss", A.key+kl, 0.50), get("size", A.key+"_size", 0.25)
	if c == nil {
		add(false, "  money: no status of the live part yet")
	} else {
		lost := n(c, "orphan") - n(c, "realized")
		// (dip109 "sl1_loss_from": "peak": the engine's status says it: the cap counts from the run's best point; without it the lines are as they were)
		peak := lim != nil && lim["loss_from"] == "peak"
		if peak {
			lost += n(c, "best")
		}
		w := n(c, "fills") >= nf || n(c, "fees") >= fee || lost+size > loss // (what it won makes room: the engine's rule)
		if lost < 0 {
			lost = 0
		}
		of := func(x int64, s string) string { // " of <the cap>", or that there is none
			if x == d110None {
				return " (no cap)"
			}
			return s
		}
		end := " of " + sol(loss) + " (one buy: " + sol(size) + ")"
		if loss == d110None {
			end = " (no cap; one buy: " + sol(size) + ")"
		}
		l := "  money (all starts of this run): fills " + d90IC(c, "fills") + of(nf, " of at most "+IC(nf)) + sep + "failed-try fees " + sol(n(c, "fees")) + of(fee, " of "+sol(fee)) + sep + "realized " + lamU(n(c, "realized"), 4) + ", lost " + sol(lost) + end
		if peak {
			l += sep + "counted from the best point " + lamU(n(c, "best"), 4)
		}
		if o := n(c, "orphan"); o > 0 {
			l += sep + sol(o) + " in positions an earlier start left open (count as lost)"
		}
		if w {
			l += sep + "A CAP IS REACHED"
		}
		if nf == d110None && fee == d110None && loss == d110None {
			l += sep + "none of its own caps: only the run's limits stop it (kill switch, profit lock, breaker, fee budget)"
		}
		add(w, l)
		m := (&JObj{}).Set("fills", n(c, "fills")).Set("fees", n(c, "fees")).Set("realized", n(c, "realized")).Set("orphan", n(c, "orphan")).Set("lost", lost).
			Set("limits", (&JObj{}).Set("fills", d110J(nf)).Set("fees", d110J(fee)).Set("loss", d110J(loss)).Set("size", size)).Set("source", src)
		if peak {
			m.Set("loss_from", "peak").Set("best", n(c, "best"))
		}
		s.JSON.Set("live_money", m)
	}
	if S == nil {
		return
	}
	a := mapOf(S["arm"])
	kv := func(v any) string {
		if t := d90SortedS(d90Sorted(mapOf(v)), nil); t != "" {
			return t
		}
		return "none"
	}
	tries := "sent " + d90IC(S, "sent")
	if d100B(S, "dry") {
		tries = "built (dry) " + d90IC(S, "built_dry")
	}
	add(false, "  this start: picks "+d90IC(S, "picks")+" -> coin-slots tried "+d90IC(S, "slots")+sep+"tries "+tries+", failed on chain "+d90IC(a, "failed")+sep+"fills "+d90IC(a, "fills")+", open "+d90IC(a, "open")+", closed "+d90IC(a, "closed")+", realized "+lamU(n(a, "realized"), 4)+" in "+d90IC(a, "realized_n")+sep+"unsold "+d90IC(a, "unsold"))
	add(false, "  left out: "+kv(S["skips"])+sep+"tries not sent: "+kv(S["not_sent"]))
	add(false, "  windows "+d90IC(a, "arms")+", ended: "+kv(a["ends"])+sep+"sold: "+kv(a["exits"])+sep+"his sale seen first "+d90IC(S, "sales_seen")+sep+"gave way to RA / BOTH "+d90IC(S, "yields"))
	s.JSON.Set("live_status", d90J(S))
}
