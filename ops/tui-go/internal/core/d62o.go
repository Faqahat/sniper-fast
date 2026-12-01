package core

// dip62m..o (dipmon-go-62o, 12-02): THE SHADOW ARMS on the PD7 machinery, one compact block each: SP (split), DX (devx), HM (hm1).
// Their records are also the generic per-kind PAPER blocks' (unchanged); this block reads what those do not:
//   presend_live_<kind>_result   fills (row 10: place, pnl x1.0 / x0.8), fills_x5, tries, try_fee, withheld, dump.closed, "bl", "p",
//                                HM1: dump.in_flight, fills[row].rivals_ahead, read {result, ms}, score
//   presend_live_<kind>_start    cfg.p (the rule's numbers at the start)
//   presend_live_hm1_read / _preload / _budget   dip62o holder reads, preload (re)loads, budgets reached
// A LIVE split / devx / hm1 window's fills are arm kinds of their own: their real P&L is their BY KIND row, as PD7 / BT1.
// The failed-try fees here are an ESTIMATE: would-send tries x the engine's fee per try (every try landing and failing).

import (
	"encoding/json"
	"sort"
	"strconv"
	"strings"
)

type d62oCell struct {
	Fill   bool      `json:"fill"`
	Why    string    `json:"why"`
	Place  float64   `json:"place"`
	Pnl    []float64 `json:"pnl"`
	RivAhd *float64  `json:"rivals_ahead"`
}

type d62oRes struct {
	Mode    string              `json:"mode"`
	Result  string              `json:"result"`
	Tries   float64             `json:"tries"`
	TryFee  float64             `json:"try_fee"`
	Bl      bool                `json:"bl"`
	Fills   map[string]d62oCell `json:"fills"`
	FillsX5 map[string]d62oCell `json:"fills_x5"`
	W       *float64            `json:"w"`
	Dump    *struct {
		Closed   *bool  `json:"closed"`
		InFlight string `json:"in_flight"`
		Sent     *bool  `json:"sent"`
	} `json:"dump"`
	Read *struct {
		Result string  `json:"result"`
		Ms     float64 `json:"ms"`
	} `json:"read"`
	Withheld map[string]float64 `json:"withheld"`
}

type d62oSub struct {
	windows, sales, fills, wins, fills5, tries, place1, rivAhead, rivKnown, live int64
	pnl                                                                          [2]float64
	pnl5, fee                                                                    float64
	nofill, results                                                              *OCounter
	closed                                                                       [3]int64
}

func newD62oSub() *d62oSub { return &d62oSub{nofill: NewOCounter(), results: NewOCounter()} }

type d62oArm struct {
	sub      [2]*d62oSub // clean, blocklisted wallet ("bl")
	startP   string
	withheld *OCounter
	// hm1
	reads, flight, budgets *OCounter
	readMs                 []float64
	preOK, preErr          int64
	ver, cut               string
}

type d62O struct {
	arm map[string]*d62oArm
}

var d62oKinds = map[string]string{"split": "SP", "devx": "DX", "hm1": "HM"}

func (D *D52Acc) d62oArm(k string) *d62oArm {
	if D.do == nil {
		D.do = &d62O{arm: map[string]*d62oArm{}}
	}
	a := D.do.arm[k]
	if a == nil {
		a = &d62oArm{sub: [2]*d62oSub{newD62oSub(), newD62oSub()}, withheld: NewOCounter(), reads: NewOCounter(), flight: NewOCounter(), budgets: NewOCounter()}
		D.do.arm[k] = a
	}
	return a
}

// row10: the paper cell at row 10 (the key is "10|<size>")
func d62oRow10(m map[string]d62oCell) (d62oCell, bool) {
	for k, c := range m {
		if strings.HasPrefix(k, "10|") {
			return c, true
		}
	}
	return d62oCell{}, false
}

// d62oFeed: the dip62m..o records. true: consumed (only HM1's read / preload / budget records: nothing else reads them).
func (D *D52Acc) d62oFeed(ev string, line []byte) bool {
	const pre = "presend_live_"
	if !strings.HasPrefix(ev, pre) {
		return false
	}
	mid := ev[len(pre):]
	us := strings.LastIndexByte(mid, '_')
	if us <= 0 {
		return false
	}
	kind, suf := mid[:us], mid[us+1:]
	if _, ok := d62oKinds[kind]; !ok {
		return false
	}
	switch suf {
	case "result":
		var r d62oRes
		if !decodeLoose(line, &r) {
			return false
		}
		a := D.d62oArm(kind)
		s := a.sub[0]
		if r.Bl {
			s = a.sub[1]
		}
		s.windows++
		s.results.Add(orQ(r.Result), 1)
		s.tries += int64(r.Tries)
		s.fee += r.Tries * r.TryFee
		if r.W != nil {
			s.live++
		}
		for k, n := range r.Withheld {
			a.withheld.Add(k, int64(n))
		}
		if r.Dump != nil {
			s.sales++
			switch {
			case r.Dump.Closed == nil:
				s.closed[2]++
			case *r.Dump.Closed:
				s.closed[0]++
			default:
				s.closed[1]++
			}
			if r.Dump.InFlight != "" {
				a.flight.Add(r.Dump.InFlight, 1)
			}
			if c, ok := d62oRow10(r.Fills); ok {
				if c.Fill && len(c.Pnl) >= 2 {
					s.fills++
					if c.Pnl[0] > 0 {
						s.wins++
					}
					s.pnl[0] += c.Pnl[0]
					s.pnl[1] += c.Pnl[1]
					if c.Place == 1 {
						s.place1++
					}
					if c.RivAhd != nil {
						s.rivKnown++
						if *c.RivAhd > 0 {
							s.rivAhead++
						}
					}
				} else if !c.Fill {
					s.nofill.Add(orQ(c.Why), 1)
				}
			}
			if c, ok := d62oRow10(r.FillsX5); ok && c.Fill && len(c.Pnl) >= 1 {
				s.fills5++
				s.pnl5 += c.Pnl[0]
			}
		} else {
			s.nofill.Add("no sale ("+orQ(r.Result)+")", 1)
		}
		if r.Read != nil && kind == "hm1" && r.Read.Result != "" && D.do.arm[kind].reads.Len() == 0 {
			// (the read's own records count below; a journal cut before them still shows the results' copies)
		}
		return false
	case "start":
		var o struct {
			Cfg struct {
				P map[string]any `json:"p"`
			} `json:"cfg"`
		}
		if !decodeLoose(line, &o) {
			return false
		}
		a := D.d62oArm(kind)
		if len(o.Cfg.P) > 0 {
			a.startP = strings.Join(flatKV(o.Cfg.P, ""), ", ")
			if v, ok := o.Cfg.P["hm1_version"].(string); ok {
				a.ver = v
			}
			if c, ok := numOf(o.Cfg.P["hm1_cut"]); ok {
				a.cut = strconv.FormatFloat(c, 'g', -1, 64)
			}
		}
		return false
	}
	if kind != "hm1" {
		return false
	}
	switch suf {
	case "read":
		var o struct {
			Result string  `json:"result"`
			Ms     float64 `json:"ms"`
		}
		if decodeLoose(line, &o) {
			a := D.d62oArm(kind)
			a.reads.Add(orQ(o.Result), 1)
			if o.Result != "timeout" && len(a.readMs) < 400000 {
				a.readMs = append(a.readMs, o.Ms)
			}
		}
		return true
	case "preload":
		var o struct {
			Ok bool `json:"ok"`
		}
		if decodeLoose(line, &o) {
			a := D.d62oArm(kind)
			if o.Ok {
				a.preOK++
			} else {
				a.preErr++
			}
		}
		return true
	case "budget":
		var o struct {
			Budget string `json:"budget"`
		}
		if decodeLoose(line, &o) {
			D.d62oArm(kind).budgets.Add(orQ(o.Budget), 1)
		}
		return true
	}
	return false
}

func d62oF(x float64) string {
	s := strconv.FormatFloat(x, 'f', 4, 64)
	if x >= 0 {
		return "+" + s
	}
	return s
}
func d62oPct(a, b int64) string {
	if b == 0 {
		return "-"
	}
	return strconv.FormatFloat(100*float64(a)/float64(b), 'f', 0, 64) + "%"
}
func d62oTop(c *OCounter, n int) string {
	it := c.Items()
	sort.SliceStable(it, func(i, j int) bool { return it[i].N > it[j].N })
	if len(it) > n {
		it = it[:n]
	}
	out := make([]string, 0, len(it))
	for _, x := range it {
		out = append(out, x.K+" "+IC(x.N))
	}
	if len(out) == 0 {
		return "-"
	}
	return strings.Join(out, ", ")
}

// secD62O: the shadow arms' block (nil: none of their records).
func (D *D52Acc) secD62O() *D43Section {
	if D.do == nil {
		return nil
	}
	s := &D43Section{Key: "d62o", Title: "SHADOW ARMS SP / DX / HM (paper at row 10; fees = an ESTIMATE: would-send tries x the engine's fee per try)", JSON: &JObj{}, Tones: map[int]string{}}
	sep := " " + G.Sep + " "
	mode := func(k string) string {
		if c, ok := D.ctl[k]; ok && c.Val != "" {
			return c.Val
		}
		return "log"
	}
	for _, kind := range []string{"split", "devx", "hm1"} {
		a := D.do.arm[kind]
		if a == nil {
			continue
		}
		tk := d62oKinds[kind]
		aj := &JObj{}
		head := tk + " " + strings.ToUpper(mode(kind))
		if kind == "hm1" {
			ver, cut := a.ver, a.cut
			if c, ok := D.ctl["hm1_version"]; ok && c.Val != "" {
				ver = c.Val
			}
			if c, ok := D.ctl["hm1_cut"]; ok && c.Val != "" {
				cut = c.Val
			}
			head += sep + "version " + orQ(ver) + ", cut " + orQ(cut) + sep + "verify " + mode("hm1_verify")
		}
		s.Lines = append(s.Lines, head)
		for bi, name := range []string{"clean", "blocklisted (bl)"} {
			b := a.sub[bi]
			if b.windows == 0 {
				continue
			}
			fee := b.fee / 1e9
			l := "  " + tk + " " + name + ": windows " + IC(b.windows) + " (sales " + IC(b.sales) + ", live " + IC(b.live) + ")" + sep + "paper fills " + IC(b.fills) + ", wins " + IC(b.wins) + " (" + d62oPct(b.wins, b.fills) + ")" +
				sep + "1-slot " + d62oF(b.pnl[0]) + " (x0.8 " + d62oF(b.pnl[1]) + ")" + sep + "5-slot " + IC(b.fills5) + " fills " + d62oF(b.pnl5) +
				sep + "est. failed-try fees -" + strconv.FormatFloat(fee, 'f', 4, 64) + " (" + IC(b.tries) + " tries)" + sep + "net " + d62oF(b.pnl[0]-fee) + " (x0.8 " + d62oF(b.pnl[1]-fee) + ")"
			if b.pnl[0]-fee < 0 {
				s.Tones[len(s.Lines)] = "neg"
			}
			s.Lines = append(s.Lines, l)
			riv := "n/a"
			if b.rivKnown > 0 {
				riv = d62oPct(b.rivAhead, b.rivKnown)
			}
			l2 := "     fills at place 1: " + d62oPct(b.place1, b.fills) + sep + "a known rival ahead: " + riv + sep + "no fill: " + d62oTop(b.nofill, 4)
			if kind != "hm1" && b.sales > 0 {
				l2 += sep + "sale closed the account " + IC(b.closed[0]) + " / open " + IC(b.closed[1]) + " / ? " + IC(b.closed[2])
			}
			s.Lines = append(s.Lines, l2)
			aj.Set(strings.Fields(name)[0], (&JObj{}).Set("windows", b.windows).Set("sales", b.sales).Set("fills", b.fills).Set("wins", b.wins).Set("pnl", b.pnl[0]).Set("pnl_x08", b.pnl[1]).Set("fills5", b.fills5).Set("pnl5", b.pnl5).
				Set("tries", b.tries).Set("fee_est", fee).Set("net", b.pnl[0]-fee).Set("place1", b.place1).Set("rival_ahead", b.rivAhead).Set("nofill", b.nofill.JSON()).Set("results", b.results.JSON()))
		}
		if a.withheld.Len() > 0 {
			s.Lines = append(s.Lines, "     slots withheld: "+d62oTop(a.withheld, 6))
		}
		if kind == "hm1" {
			med := "-"
			if n := len(a.readMs); n > 0 {
				ms := append([]float64(nil), a.readMs...)
				sort.Float64s(ms)
				med = strconv.FormatFloat(ms[n/2], 'f', 1, 64) + " ms"
			}
			l := "     holder reads: " + counterKV(a.reads) + sep + "median latency " + med + sep + "tries in flight at the sale: " + counterKV(a.flight) + sep + "preload loads " + IC(a.preOK) + ", refused " + IC(a.preErr)
			if a.budgets.Len() > 0 {
				l += sep + "BUDGETS REACHED: " + counterKV(a.budgets)
				s.Tones[len(s.Lines)] = "warn"
			}
			s.Lines = append(s.Lines, l)
			aj.Set("reads", a.reads.JSON()).Set("in_flight", a.flight.JSON()).Set("budgets", a.budgets.JSON())
		}
		if a.startP != "" {
			s.Lines = append(s.Lines, "     start: "+a.startP)
		}
		s.JSON.Set(kind, aj)
	}
	if len(s.Lines) == 0 {
		return nil
	}
	return s
}

var _ = json.Marshal
