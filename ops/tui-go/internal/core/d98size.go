// dip98: SIZE BY FLAGS block (the engine's ps98_fsz.rs): T2 / RE-ARM tries whose size may depend on the two flags of their slot, S2 (SEER's
// re-trained model) and the rivals' record; and the exit E1, log only.
//
// The table is made of the trades themselves: "fsz" on presend_live_fill / presend_live_realized (class, today's size, the size used), per arm and
// class, at today's size and at the bigger one: fills, wins, return, SOL. "flag_size_alt" = the same fill replayed at the other size, "e1_exit" =
// the same bag sold 5 slots later: both are REPLAYS of the curve behind our real fill (plain = kind, cautious = hard), never part of any P&L.
// flag_size_status (each minute) and run_end's "dip98_flag_size" give the mode, the stops and whether the flags are known.
// A journal without any of them = no block, no JSON key: dipmon-go-97's output.
package core

import (
	"bytes"
	"math"
	"strconv"
	"strings"
)

type d98Cell struct {
	fills, rz, wins int64
	spend, pnl      float64 // SOL, the realized ones
}

// d98Sum: replayed differences a fill (SOL): plain, cautious
type d98Sum struct {
	n            int64
	p, c, pp, cc float64
	buy, sell    float64 // what others traded in the 5 slots behind our exit
	afterN       int64
}

func (s *d98Sum) add(p, c float64) { s.n++; s.p += p; s.c += c; s.pp += p * p; s.cc += c * c }

type d98Acc struct {
	st, end map[string]any
	nSt     int
	state   string
	stop    string
	// arm ("T2", "RA") -> class ("both", "one", "none", "na") -> [today's size, bigger]
	by  map[string]map[string]*[2]d98Cell
	alt map[string]*d98Sum // class + " down" (a bigger fill at today's size) / " up"
	at  map[string]float64 // the newest other size, SOL
	e1  [2]d98Sum          // [the rule holds, all the other fills]
	no  map[string]int64
	noW map[int64]bool // the windows counted there (one fill can say it twice: for the other size and for E1)
}

func (D *D52Acc) d98() *d98Acc {
	if D.d98s == nil {
		D.d98s = &d98Acc{by: map[string]map[string]*[2]d98Cell{}, alt: map[string]*d98Sum{}, at: map[string]float64{}, no: map[string]int64{}, noW: map[int64]bool{}}
	}
	return D.d98s
}

// a followed fill that could not be replayed, once
func (A *d98Acc) addNo(o map[string]any) {
	w := int64(d91F(o, "w"))
	if !A.noW[w] {
		A.noW[w] = true
		A.no[d90S(o["no"])]++
	}
}

func d98Cls(s string) string {
	if s == "s2" || s == "rec" {
		return "one"
	}
	return s
}

func (A *d98Acc) cell(arm, cls string, big bool) *d98Cell {
	if A.by[arm] == nil {
		A.by[arm] = map[string]*[2]d98Cell{}
	}
	c := d98Cls(cls)
	if A.by[arm][c] == nil {
		A.by[arm][c] = &[2]d98Cell{}
	}
	if big {
		return &A.by[arm][c][1]
	}
	return &A.by[arm][c][0]
}

var d98Key = []byte(`"fsz":{`)

// d98Look: our fills and results that carry the part's field (looked at, never consumed)
func (D *D52Acc) d98Look(ev, line []byte) {
	fill := string(ev) == "presend_live_fill"
	if !fill && string(ev) != "presend_live_realized" || !bytes.Contains(line, d98Key) {
		return
	}
	o := d90Decode(line)
	f := mapOf(o["fsz"])
	if f == nil {
		return
	}
	arm := "T2"
	if d90S(o["kind"]) == "rearm" {
		arm = "RA"
	}
	used, base := d91F(f, "used"), d91F(f, "base")
	c := D.d98().cell(arm, d90S(f["cls"]), used > base)
	if fill {
		c.fills++
		return
	}
	pnl := d91F(o, "pnl")
	c.rz++
	c.spend += used / 1e9
	c.pnl += pnl / 1e9
	if pnl > 0 {
		c.wins++
	}
}

// d98Feed: the part's own records (consumed: nobody else knows them)
func (D *D52Acc) d98Feed(ev string, line []byte) bool {
	o := d90Decode(line)
	if o == nil {
		return true
	}
	A := D.d98()
	switch ev {
	case "flag_size_status":
		A.st = o
		A.nSt++
		A.state = d90S(o["state"])
	case "flag_size_state":
		A.state = d90S(o["state"])
	case "flag_size_budget":
		A.stop = d90S(o["why"]) + ": " + d90S(o["what"])
	case "flag_size_alt":
		if o["no"] != nil {
			A.addNo(o)
			return true
		}
		// (what the fill really spent and the size it is replayed at)
		k := d98Cls(d90S(o["cls"])) + " up"
		if d91F(o, "at") < d91F(o, "spend") {
			k = d98Cls(d90S(o["cls"])) + " down"
		}
		if A.alt[k] == nil {
			A.alt[k] = &d98Sum{}
		}
		A.alt[k].add(d91F(o, "plain")/1e9, d91F(o, "cautious")/1e9)
		A.at[k] = d91F(o, "at") / 1e9
	case "e1_exit":
		if o["no"] != nil {
			A.addNo(o)
			return true
		}
		s := &A.e1[1]
		if r, _ := o["rule"].(bool); r {
			s = &A.e1[0]
		}
		s.add(d91F(o, "plain")/1e9, d91F(o, "cautious")/1e9)
		if a := mapOf(o["after5"]); a != nil {
			s.afterN++
			s.buy += d91F(a, "buy_sol") / 1e9
			s.sell += d91F(a, "sell_sol") / 1e9
		}
	default:
		return false
	}
	return true
}

// d98End: run_end's "dip98_flag_size" (at the top level or under "presend_live")
func (D *D52Acc) d98End(o map[string]any, line []byte) {
	if mapOf(o["dip98_flag_size"]) == nil && mapOf(mapOf(o["presend_live"])["dip98_flag_size"]) == nil {
		return
	}
	raw := d90Decode(line)
	if raw == nil {
		raw = o
	}
	for _, rs := range []map[string]any{raw, mapOf(raw["presend_live"])} {
		if m := mapOf(rs["dip98_flag_size"]); m != nil {
			D.d98().end = m
			D.d98().state = d90S(m["state"])
		}
	}
}

func d98R(x float64) PyFloat { return PyFloat(math.Round(x*1e6) / 1e6) }

func d98Sg(x float64, d int) string { // +0.0012
	s := strconv.FormatFloat(x, 'f', d, 64)
	if x >= 0 {
		s = "+" + s
	}
	return s
}

func (c *d98Cell) text() string {
	if c.fills == 0 && c.rz == 0 {
		return "-"
	}
	s := IC(c.fills) + " fills"
	if c.rz > 0 {
		s += ", wins " + IC(c.wins) + "/" + IC(c.rz)
		if c.spend > 0 {
			s += ", " + d98Sg(100*c.pnl/c.spend, 1) + " %"
		}
		s += ", " + solU(c.pnl, 4)
	}
	return s
}
func (c *d98Cell) json() *JObj {
	j := &JObj{}
	j.Set("fills", c.fills)
	j.Set("realized_n", c.rz)
	j.Set("wins", c.wins)
	j.Set("spend", d98R(c.spend))
	j.Set("pnl", d98R(c.pnl))
	return j
}

// mean and its error, a fill
func d98Mean(n int64, s, ss float64) (float64, float64) {
	if n == 0 {
		return 0, 0
	}
	m := s / float64(n)
	if n < 2 {
		return m, 0
	}
	return m, math.Sqrt(math.Max(ss/float64(n)-m*m, 0) / float64(n-1))
}
func (s *d98Sum) text() string {
	p, pe := d98Mean(s.n, s.p, s.pp)
	c, ce := d98Mean(s.n, s.c, s.cc)
	se := func(x float64) string {
		if s.n < 2 {
			return ""
		}
		return " (se " + strconv.FormatFloat(x, 'f', 5, 64) + ")"
	}
	return IC(s.n) + " fills, a fill: plain " + d98Sg(p, 5) + se(pe) + ", cautious " + d98Sg(c, 5) + se(ce)
}
func (s *d98Sum) json() *JObj {
	j := &JObj{}
	p, pe := d98Mean(s.n, s.p, s.pp)
	c, ce := d98Mean(s.n, s.c, s.cc)
	j.Set("n", s.n)
	j.Set("plain_mean", d98R(p))
	j.Set("plain_se", d98R(pe))
	j.Set("cautious_mean", d98R(c))
	j.Set("cautious_se", d98R(ce))
	return j
}

var d98State = map[string]string{"sr1_off": "\"sr1\" is off", "model_loading": "its model is loading", "model_no_tables": "the model has no tables", "model_no_date": "the model has no date (load the day's model)",
	"model_old": "the model is too old", "records_closed": "the record list or its stream is stale"}

func (D *D52Acc) secD98Size() *D43Section {
	A := D.d98s
	if A == nil {
		return nil
	}
	S, src := A.st, "the last flag_size_status"
	if A.end != nil {
		S, src = A.end, "run_end"
	}
	s := &D43Section{Key: "d98size", Title: "SIZE BY FLAGS (dip98: the flags S2 and record of a T2 / RE-ARM try's slot; the exit E1)", JSON: &JObj{}, Tones: map[int]string{}}
	warn := func(l string) { s.Tones[len(s.Lines)] = "warn"; s.Lines = append(s.Lines, l) }
	sep := " " + G.Sep + " "
	mode, e1 := "", ""
	if S != nil {
		q := mapOf(S["asked"])
		mode = d90S(S["mode"])
		one := "today's size (" + d90S(q["flag_size_one_log"]) + " written down)"
		if q["flag_size_one"] != nil {
			one = d90S(q["flag_size_one"])
		}
		arms, _ := q["flag_size_arms"].([]any)
		var an []string
		for _, a := range arms {
			an = append(an, d90S(a))
		}
		s.Lines = append(s.Lines, strings.ToUpper(mode)+sep+"both flags "+d90S(q["flag_size_both"])+", one flag "+one+", at most "+d90S(q["flag_size_max"])+sep+strings.Join(an, " + "))
		b := mapOf(S["big"])
		s.Lines = append(s.Lines, "  enlarged fills "+d90IC(b, "fills")+" of "+d90S(q["flag_size_max_fills"])+", their result "+solU(d91F(b, "pnl")/1e9, 4)+" (stop at -"+d90S(q["flag_size_loss_cap"])+")")
		if h, _ := S["held"].(bool); h {
			warn("  HELD at log since the first read")
		}
		if S["budget"] != nil && A.stop == "" {
			A.stop = d90S(S["budget"])
		} else if S["budget"] == nil {
			A.stop = ""
		}
		e1 = d90S(mapOf(S["e1"])["mode"])
	} else {
		s.Lines = append(s.Lines, "no status record yet")
	}
	if A.stop != "" {
		warn("  ITS OWN STOP REACHED (" + A.stop + "): back at log, every try at today's size")
	}
	if A.state != "" && A.state != "ok" && A.state != "off" {
		w := d98State[A.state]
		if w == "" {
			w = A.state
		}
		warn("  NO FLAGS (" + w + "): every try at today's size")
	}
	jb := &JObj{}
	for _, arm := range []string{"T2", "RA"} {
		if A.by[arm] == nil {
			continue
		}
		ja := &JObj{}
		for _, k := range [][2]string{{"both", "both flags"}, {"one", "one flag"}, {"none", "no flag"}, {"na", "not known"}} {
			c := A.by[arm][k[0]]
			if c == nil {
				continue
			}
			l := "  " + PadRight(arm, 3) + " " + PadRight(k[1], 11) + " today's size: " + c[0].text()
			if c[1].fills+c[1].rz > 0 {
				l += sep + "bigger: " + c[1].text()
			}
			s.Lines = append(s.Lines, l)
			jc := &JObj{}
			jc.Set("today", c[0].json())
			jc.Set("bigger", c[1].json())
			ja.Set(k[0], jc)
		}
		jb.Set(arm, ja)
	}
	s.JSON.Set("by", jb)
	jalt := &JObj{}
	for _, k := range [][2]string{{"both down", "the enlarged fills at today's size instead"}, {"both up", "both flags at %s instead"}, {"one down", "the enlarged one-flag fills at today's size instead"}, {"one up", "one flag at %s instead"}} {
		x := A.alt[k[0]]
		if x == nil {
			continue
		}
		s.Lines = append(s.Lines, "  replay, "+strings.Replace(k[1], "%s", strconv.FormatFloat(A.at[k[0]], 'f', 3, 64), 1)+": "+x.text())
		jalt.Set(k[0], x.json())
	}
	s.JSON.Set("replay_other_size", jalt)
	if e1 != "" && e1 != "off" || A.e1[0].n+A.e1[1].n > 0 {
		je := &JObj{}
		for i, nm := range []string{"E1 (log): many buyers beside us and a flag", "E1's other fills"} {
			x := &A.e1[i]
			s.Lines = append(s.Lines, "  "+nm+", sold 5 slots after the buy instead: "+x.text())
			if x.afterN > 0 {
				s.Lines = append(s.Lines, "    in the 5 slots behind our real exit others bought "+strconv.FormatFloat(x.buy/float64(x.afterN), 'f', 2, 64)+" and sold "+strconv.FormatFloat(x.sell/float64(x.afterN), 'f', 2, 64)+" "+unitS()+" a fill")
			}
			j := x.json()
			if x.afterN > 0 {
				j.Set("others_bought_after_exit", d98R(x.buy/float64(x.afterN)))
				j.Set("others_sold_after_exit", d98R(x.sell/float64(x.afterN)))
			}
			je.Set([]string{"rule", "other"}[i], j)
		}
		s.JSON.Set("e1", je)
	}
	if len(A.no) > 0 {
		var ps []string
		jn := &JObj{}
		for _, k := range d68Keys(A.no) {
			ps = append(ps, k+" "+IC(A.no[k]))
			jn.Set(k, A.no[k])
		}
		s.Lines = append(s.Lines, "  fills without a replay: "+strings.Join(ps, ", "))
		s.JSON.Set("no_replay", jn)
	}
	s.Lines = append(s.Lines, "  source: the trades' own records; settings from "+src+" ("+IC(int64(A.nSt))+" status records)")
	s.JSON.Set("mode", mode)
	s.JSON.Set("state", A.state)
	s.JSON.Set("stop", A.stop)
	s.JSON.Set("source", src)
	return s
}
