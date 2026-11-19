package core

// dip53 (dipmon-go-53, 11-19): the fourth arm kind "mh1" = MH1, the Mayhem pre-send rule. LOG / PAPER ONLY in the engine
// (ps53_mh1.rs: nothing is ever sent), so everything here is PAPER and never part of the run P&L.
//
//   presend_live_mh1_start   the configuration and the mode
//   presend_live_mh1         one per window that CROSSED (end cross | cross_nofill): six paper rows, each with BOTH own-impact
//                            conventions (pnl = our tokens out of the pool, pnl_c = the cautious one)
//   presend_live_mh1_hour    counters per PKT hour for ALL windows (most never cross and have no record of their own)
//   run_end.presend_live.mh1 the engine's totals, trades fed / dropped
//
// The block sums the hour records; without one (a run cut before its first hour) it falls back to the cross records' rows
// and says so (no window count, so no hit rate). pnl and pnl_c are always shown side by side: the two conventions can have
// opposite signs (11-18, row 20: +78.7 vs -131.3 SOL).

import (
	"encoding/json"
	"sort"
	"strconv"
	"strings"
)

var mh1Rows = []int{5, 10, 20, 40, 80, -1}

func mh1RowName(r int) string {
	if r == -1 {
		return "end"
	}
	return strconv.Itoa(r)
}

type mh1Row struct {
	Fills     float64
	Pnl, PnlC float64
}

// mh1Sum: the counters of the hour records (or of the cross records, the fallback).
type mh1Sum struct {
	n                        int64 // records summed
	windows, armedSlots      float64
	ends                     *OCounter
	tries                    [2]float64
	bill                     [2][2]float64 // [fee level][3 / 5 tries per slot], SOL
	rows                     map[int]*mh1Row
	bSlots, freeSum          float64
	winSlots                 float64
	served                   [2]float64
	trades, agent, seenFirst float64
	leadSum                  float64
}

func newMH1Sum() *mh1Sum { return &mh1Sum{ends: NewOCounter(), rows: map[int]*mh1Row{}} }

func (s *mh1Sum) row(r int) *mh1Row {
	x := s.rows[r]
	if x == nil {
		x = &mh1Row{}
		s.rows[r] = x
	}
	return x
}

func (s *mh1Sum) rowOrder() []int {
	seen := map[int]bool{}
	var out []int
	for _, r := range mh1Rows {
		if s.rows[r] != nil {
			out = append(out, r)
			seen[r] = true
		}
	}
	var rest []int
	for r := range s.rows {
		if !seen[r] {
			rest = append(rest, r)
		}
	}
	sort.Ints(rest)
	return append(out, rest...)
}

func (s *mh1Sum) addTries(tries []float64, bill [][]float64) {
	for i := 0; i < 2 && i < len(tries); i++ {
		s.tries[i] += tries[i]
	}
	for j := 0; j < 2 && j < len(bill); j++ {
		for i := 0; i < 2 && i < len(bill[j]); i++ {
			s.bill[j][i] += bill[j][i]
		}
	}
}

// d53MH1: the MH1 records of the whole file.
type d53MH1 struct {
	hasStart              bool
	startT                int64
	preload               string
	pSize, pTp, pTimer    float64
	pLimit                float64
	globalCap, startBooks float64
	hasCap                bool
	size                  float64    // SOL (the records')
	perSlot               [2]float64 // tries per armed slot (3, 5)
	fee                   [2]float64 // a failed try's fee, SOL (5,110 and 10,500 lamports)
	hour                  *mh1Sum
	hours                 []string // hour_pkt of each hour record (the last 3 kept)
	books, openWin        float64
	cross                 *mh1Sum // the cross records: windows = records, ends, armed slots, tries, rows
	crossSince            int64   // cross records after the newest hour record
	exits                 *OCounter
	leadN                 int64
	leadSum               float64
	lastMode              string
	lastT                 int64
	end                   map[string]any // run_end's mh1 object
	bad                   int64
}

func newD53MH1() *d53MH1 {
	return &d53MH1{hour: newMH1Sum(), cross: newMH1Sum(), exits: NewOCounter(), perSlot: [2]float64{3, 5}}
}

type mh1Rec struct {
	Mode       string             `json:"mode"`
	End        string             `json:"end"`
	ArmedSlots float64            `json:"armed_slots"`
	Tries      []float64          `json:"tries"`
	TryBill    [][]float64        `json:"try_bill"`
	TryFee     []float64          `json:"try_fee"`
	PerSlot    []float64          `json:"tries_per_slot"`
	Size       float64            `json:"size"`
	T          float64            `json:"t"`
	Windows    float64            `json:"windows"`
	Ends       map[string]float64 `json:"ends"`
	HourPkt    string             `json:"hour_pkt"`
	Trades     float64            `json:"trades"`
	Agent      float64            `json:"agent_trades"`
	SeenFirst  float64            `json:"crosses_seen_before_exec"`
	LeadAvg    *float64           `json:"lead_ms_avg"`
	Books      *float64           `json:"books"`
	OpenWin    *float64           `json:"open_windows"`
	GlobalCap  *float64           `json:"global_cap"`
	Rows       []struct {
		Row   *float64 `json:"row"`
		Fill  bool     `json:"fill"`
		Fills float64  `json:"fills"`
		Exit  string   `json:"exit"`
		Pnl   float64  `json:"pnl"`
		PnlC  float64  `json:"pnl_c"`
	} `json:"rows"`
	Seen *struct {
		LeadMs *float64 `json:"lead_ms"`
	} `json:"seen"`
	Budget *struct {
		Slots       float64   `json:"slots"`
		FreeAvg     float64   `json:"free_avg"`
		WindowSlots float64   `json:"window_slots"`
		Served      []float64 `json:"served"`
	} `json:"budget"`
	Cfg *struct {
		Preload *string `json:"preload"`
		Params  *struct {
			Size    float64   `json:"size"`
			Tp      float64   `json:"tp"`
			Timer   float64   `json:"timer"`
			Limit   float64   `json:"limit"`
			Tries   []float64 `json:"tries"`
			FailFee []float64 `json:"fail_fee"`
		} `json:"params"`
	} `json:"cfg"`
}

func (m *d53MH1) note(mode string, t int64) {
	if t >= m.lastT {
		if mode != "" {
			m.lastMode = mode
		} else if m.lastMode == "" {
			m.lastMode = "log" // the rule only writes records while it logs
		}
		m.lastT = t
	}
}

func (m *d53MH1) pair(dst *[2]float64, src []float64) {
	for i := 0; i < 2 && i < len(src); i++ {
		if src[i] > 0 {
			dst[i] = src[i]
		}
	}
}

// mh1Feed: one MH1 record (suf "start", "" = a crossed window, "hour").
func (D *D52Acc) mh1Feed(suf string, line []byte) {
	var r mh1Rec
	if !decodeLoose(line, &r) {
		D.bad++
		return
	}
	if D.mh1 == nil {
		D.mh1 = newD53MH1()
	}
	m := D.mh1
	t := int64(r.T)
	if r.Size > 0 {
		m.size = r.Size
	}
	switch suf {
	case "start":
		m.hasStart, m.startT = true, t
		if r.Cfg != nil {
			if r.Cfg.Preload != nil {
				m.preload = *r.Cfg.Preload
			}
			if p := r.Cfg.Params; p != nil {
				m.pSize, m.pTp, m.pTimer, m.pLimit = p.Size, p.Tp, p.Timer, p.Limit
				m.pair(&m.perSlot, p.Tries)
				m.pair(&m.fee, p.FailFee)
				if m.size == 0 {
					m.size = p.Size
				}
			}
		}
		if r.GlobalCap != nil {
			m.globalCap, m.hasCap = *r.GlobalCap, true
		}
		if r.Books != nil {
			m.startBooks = *r.Books
		}
		m.note(r.Mode, t)
	case "hour":
		h := m.hour
		h.n++
		h.windows += r.Windows
		h.armedSlots += r.ArmedSlots
		ks := make([]string, 0, len(r.Ends))
		for k := range r.Ends {
			ks = append(ks, k)
		}
		sort.Strings(ks)
		for _, k := range ks {
			h.ends.Add(k, int64(r.Ends[k]))
		}
		h.addTries(r.Tries, r.TryBill)
		for _, x := range r.Rows {
			if x.Row == nil {
				continue
			}
			a := h.row(int(*x.Row))
			a.Fills += x.Fills
			a.Pnl += x.Pnl
			a.PnlC += x.PnlC
		}
		if b := r.Budget; b != nil {
			h.bSlots += b.Slots
			h.freeSum += b.FreeAvg * b.Slots
			h.winSlots += b.WindowSlots
			for i := 0; i < 2 && i < len(b.Served); i++ {
				h.served[i] += b.Served[i]
			}
		}
		h.trades += r.Trades
		h.agent += r.Agent
		h.seenFirst += r.SeenFirst
		if r.LeadAvg != nil {
			h.leadSum += *r.LeadAvg * r.SeenFirst
		}
		m.pair(&m.perSlot, r.PerSlot)
		m.pair(&m.fee, r.TryFee)
		if r.Books != nil {
			m.books = *r.Books
		}
		if r.OpenWin != nil {
			m.openWin = *r.OpenWin
		}
		if r.HourPkt != "" {
			m.hours = append(m.hours, r.HourPkt)
			if len(m.hours) > 3 {
				m.hours = append([]string(nil), m.hours[len(m.hours)-3:]...)
			}
		}
		m.crossSince = 0
		m.note("", t)
	default:
		if r.End == "" && len(r.Rows) == 0 { // not a window record
			return
		}
		c := m.cross
		c.n++
		c.windows++
		m.crossSince++
		c.ends.Add(orQ(r.End), 1)
		c.armedSlots += r.ArmedSlots
		c.addTries(r.Tries, r.TryBill)
		for _, x := range r.Rows {
			if x.Row == nil {
				continue
			}
			a := c.row(int(*x.Row))
			if x.Fill {
				a.Fills++
				a.Pnl += x.Pnl
				a.PnlC += x.PnlC
				m.exits.Add(orQ(x.Exit), 1)
			}
		}
		if r.Seen != nil && r.Seen.LeadMs != nil {
			m.leadN++
			m.leadSum += *r.Seen.LeadMs
		}
		m.pair(&m.perSlot, r.Tries)
		m.note("", t)
	}
}

// mh1End: run_end's mh1 object ({mode, mayhem_tokens, fed, dropped, agent_txs_seen_before_exec, totals}).
func (D *D52Acc) mh1End(o map[string]any) {
	for _, m := range []map[string]any{o, mapOf(o["presend_live"])} {
		x := mapOf(m["mh1"])
		if x == nil {
			continue
		}
		if _, ok := x["totals"]; !ok {
			if _, ok := x["fed"]; !ok {
				continue
			}
		}
		if D.mh1 == nil {
			D.mh1 = newD53MH1()
		}
		D.mh1.end = x
		if s, ok := x["mode"].(string); ok && s != "" {
			D.mh1.lastMode = s
		}
	}
}

func mapOf(v any) map[string]any {
	m, _ := v.(map[string]any)
	return m
}

func numOf(v any) (float64, bool) {
	switch x := v.(type) {
	case float64:
		return x, true
	case json.Number:
		f, err := x.Float64()
		return f, err == nil
	}
	return 0, false
}

func icf(x float64) string { return IC(int64(x + 0.5)) }

func share1(n, d float64) string {
	if d <= 0 {
		return G.Dash
	}
	return F(100*n/d, 1) + "%"
}

func (D *D52Acc) secMH1() *D43Section {
	m := D.mh1
	if m == nil {
		return nil
	}
	s := &D43Section{Key: "paper_mh1", Title: "MH1 PAPER (Mayhem pre-send, log records of kind \"mh1\": PAPER, nothing is sent, never part of the run total)", JSON: &JObj{}}
	J := s.JSON
	J.Set("kind", "mh1").Set("paper", true).Set("mode", optStr(m.lastMode))
	sep := " " + G.Sep + " "
	head := "PAPER" + sep + "mode " + strings.ToUpper(orQ(m.lastMode))
	if m.size > 0 {
		head += sep + "size " + F(m.size, 3) + " SOL"
	}
	head += sep + "tries " + G0(m.perSlot[0]) + " / " + G0(m.perSlot[1]) + " per armed slot"
	feeL := [2]int64{int64(m.fee[0]*1e9 + 0.5), int64(m.fee[1]*1e9 + 0.5)}
	for j := range feeL { // no start / hour record (they name the fees): the bills over the tries
		if c := m.cross; feeL[j] == 0 && c.tries[0] > 0 && c.bill[j][0] > 0 {
			feeL[j] = int64(c.bill[j][0]/c.tries[0]*1e9 + 0.5)
		}
	}
	if feeL[0] > 0 {
		head += sep + "a failed try " + IC(feeL[0]) + " / " + IC(feeL[1]) + " lamports"
	}
	if m.pTp > 0 || m.pTimer > 0 {
		head += sep + "exit tp " + G0(m.pTp) + ", timer " + G0(m.pTimer)
	}
	if bk := max(m.books, m.startBooks); bk > 0 {
		head += sep + "books " + icf(bk)
	}
	if m.hasCap {
		head += sep + "global cap " + G0(m.globalCap) + " tries/s"
	}
	s.Lines = append(s.Lines, head)
	src, fallback := m.hour, false
	if m.hour.n == 0 {
		src, fallback = m.cross, true
	}
	J.Set("source", map[bool]string{false: "hour_records", true: "cross_records"}[fallback]).Set("hour_records", m.hour.n).Set("cross_records", m.cross.n)
	crossed := float64(src.ends.Get("cross") + src.ends.Get("cross_nofill"))
	if fallback {
		s.Lines = append(s.Lines, "NO hour record yet: the figures below are sums of the "+IC(m.cross.n)+" CROSSED windows' own records only (windows that never crossed are not counted: no window total, no hit rate, tries of crossed windows only)")
		s.Lines = append(s.Lines, "crossed windows "+IC(m.cross.n)+": "+counterKV(m.cross.ends)+sep+"their armed slots "+icf(src.armedSlots))
	} else {
		l := "windows " + icf(src.windows) + ": " + counterKV(src.ends) + sep + "qualifying-sell hit rate (crossed / windows) " + share1(crossed, src.windows) +
			sep + "armed slots " + icf(src.armedSlots)
		if src.windows > 0 {
			l += " (" + F(src.armedSlots/src.windows, 2) + " per window)"
		}
		l += sep + IC(src.n) + " hour record(s)"
		if len(m.hours) > 0 {
			l += ", newest " + m.hours[len(m.hours)-1] + " PKT"
		}
		if m.crossSince > 0 {
			l += sep + IC(m.crossSince) + " crossed windows since it (not in the sums yet)"
		}
		s.Lines = append(s.Lines, l)
		J.Set("windows", int64(src.windows)).Set("hit_rate", PyFloat(round6(crossed/max(src.windows, 1))))
	}
	J.Set("ends", src.ends.JSON()).Set("crossed", int64(crossed)).Set("armed_slots", int64(src.armedSlots))
	// the paper rows: both conventions, always side by side
	s.Lines = append(s.Lines, "PAPER net by position row behind the crossing sell (row \"end\" = the slot's end), BOTH own-impact conventions side by side, SOL:")
	s.Pre = append(s.Pre, len(s.Lines))
	s.Lines = append(s.Lines, "  "+PadRight("row", 6)+PadLeft("fills", 8)+PadLeft("pnl (own tokens out)", 22)+PadLeft("pnl_c (cautious)", 18))
	rj := &JObj{}
	order := src.rowOrder()
	for _, r := range order {
		a := src.rows[r]
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, "  "+PadRight(mh1RowName(r), 6)+PadLeft(icf(a.Fills), 8)+PadLeft(FS(a.Pnl, 4), 22)+PadLeft(FS(a.PnlC, 4), 18))
		rj.Set(mh1RowName(r), (&JObj{}).Set("fills", int64(a.Fills+0.5)).Set("pnl", PyFloat(round6(a.Pnl))).Set("pnl_c", PyFloat(round6(a.PnlC))))
	}
	J.Set("rows", rj)
	// the tries and their bill
	feeName := func(j int) string {
		if feeL[j] > 0 {
			return IC(feeL[j])
		}
		return "fee " + strconv.Itoa(j+1)
	}
	s.Lines = append(s.Lines, "would-send tries: "+icf(src.tries[0])+" at "+G0(m.perSlot[0])+" per armed slot, "+icf(src.tries[1])+" at "+G0(m.perSlot[1])+
		sep+"their bill if every try lands and fails, SOL: at "+feeName(0)+" lamports "+F(src.bill[0][0], 4)+" / "+F(src.bill[0][1], 4)+
		", at "+feeName(1)+" lamports "+F(src.bill[1][0], 4)+" / "+F(src.bill[1][1], 4))
	J.Set("tries", []any{int64(src.tries[0] + 0.5), int64(src.tries[1] + 0.5)}).
		Set("try_bill", []any{[]any{PyFloat(round6(src.bill[0][0])), PyFloat(round6(src.bill[0][1]))}, []any{PyFloat(round6(src.bill[1][0])), PyFloat(round6(src.bill[1][1]))}})
	s.Lines = append(s.Lines, "PAPER net of the tries, pnl | pnl_c per row, by tries per armed slot @ a failed try's fee (lamports), SOL:")
	h := "  " + PadRight("row", 6)
	type sc struct{ j, i int }
	scs := []sc{{0, 0}, {0, 1}, {1, 0}, {1, 1}}
	for _, c := range scs {
		h += PadLeft(G0(m.perSlot[c.i])+" @ "+feeName(c.j), 24)
	}
	s.Pre = append(s.Pre, len(s.Lines))
	s.Lines = append(s.Lines, h)
	nj := &JObj{}
	for _, r := range order {
		a := src.rows[r]
		l := "  " + PadRight(mh1RowName(r), 6)
		o := &JObj{}
		for _, c := range scs {
			b := src.bill[c.j][c.i]
			l += PadLeft(FS(a.Pnl-b, 3)+" | "+FS(a.PnlC-b, 3), 24)
			o.Set(G0(m.perSlot[c.i])+"@"+strconv.FormatInt(feeL[c.j], 10), []any{PyFloat(round6(a.Pnl - b)), PyFloat(round6(a.PnlC - b))})
		}
		s.Pre = append(s.Pre, len(s.Lines))
		s.Lines = append(s.Lines, l)
		nj.Set(mh1RowName(r), o)
	}
	J.Set("net_of_tries", nj)
	if !fallback {
		free := G.Dash
		if src.bSlots > 0 {
			free = F(src.freeSum/src.bSlots, 1)
		}
		s.Lines = append(s.Lines, "send budget (log): the free pre-send capacity could have served "+share1(src.served[0], src.winSlots)+" of the armed window-slots at "+G0(m.perSlot[0])+
			" tries per slot ("+icf(src.served[0])+" of "+icf(src.winSlots)+"), "+share1(src.served[1], src.winSlots)+" at "+G0(m.perSlot[1])+" ("+icf(src.served[1])+")"+
			sep+"free tries/s avg "+free+" over "+icf(src.bSlots)+" slots")
		lead := G.Dash
		if src.seenFirst > 0 {
			lead = F(src.leadSum/src.seenFirst, 1) + " ms"
		}
		s.Lines = append(s.Lines, "lead: crossing sells seen BEFORE execution "+icf(src.seenFirst)+" of "+icf(crossed)+" crossed windows ("+share1(src.seenFirst, crossed)+")"+sep+"average lead "+lead)
		J.Set("budget", (&JObj{}).Set("window_slots", int64(src.winSlots)).Set("served", []any{int64(src.served[0]), int64(src.served[1])}).
			Set("served_share", []any{PyFloat(round6(src.served[0] / max(src.winSlots, 1))), PyFloat(round6(src.served[1] / max(src.winSlots, 1)))}).
			Set("free_avg", PyFloat(round6(src.freeSum/max(src.bSlots, 1)))).Set("slots", int64(src.bSlots)))
		J.Set("seen_before_exec", int64(src.seenFirst))
	} else {
		lead := G.Dash
		if m.leadN > 0 {
			lead = F(m.leadSum/float64(m.leadN), 1) + " ms"
		}
		s.Lines = append(s.Lines, "lead: crossing sells seen BEFORE execution "+IC(m.leadN)+" of "+IC(m.cross.n)+" crossed windows"+sep+"average lead "+lead+sep+"send budget: in the hour records only")
	}
	feed := ""
	if !fallback {
		feed = "trades fed " + icf(src.trades) + " (the agent's " + icf(src.agent) + ")"
	}
	if e := m.end; e != nil {
		if feed != "" {
			feed += sep
		}
		feed += "engine at the end: fed " + anyStr(e["fed"]) + ", DROPPED " + anyStr(e["dropped"]) + ", Mayhem tokens " + anyStr(e["mayhem_tokens"]) +
			", agent txs seen before execution " + anyStr(e["agent_txs_seen_before_exec"])
		if tot := mapOf(e["totals"]); tot != nil && !fallback {
			if w, ok := numOf(tot["windows"]); ok {
				feed += ", windows " + icf(w)
				if w != src.windows {
					feed += " (the hour records sum to " + icf(src.windows) + ")"
				}
			}
		}
		J.Set("engine_end", JSONCompact(e))
	} else {
		if feed != "" {
			feed += sep
		}
		feed += "dropped: in run_end only (no end record yet)"
	}
	s.Lines = append(s.Lines, feed)
	if m.cross.n > 0 && !fallback {
		l := "crossed windows with their own record " + IC(m.cross.n) + ": " + counterKV(m.cross.ends)
		if m.exits.Len() > 0 {
			l += sep + "paper exits of the filled rows: " + counterKV(m.exits)
		}
		s.Lines = append(s.Lines, l)
	} else if m.exits.Len() > 0 {
		s.Lines = append(s.Lines, "paper exits of the filled rows: "+counterKV(m.exits))
	}
	J.Set("exits", m.exits.JSON())
	return s
}
