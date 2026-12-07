package core

// dip67 (engine 12-07, dipmon-go-67): the GRAD-DUMP (GD) block. A run without a "gd" key writes none of these records: no block, the
// snapshot / JSON exactly as dipmon-go-65's.
//
//   gd_trigger     every fleet pool sell decided: pass / why, ds (slots after the pool's first trade), slots_after_mig, sell_sol, mode,
//                  would_fire / fired / not_sent
//   gd_paper       a passing trigger's paper (+400 slots later): rows pre / s30 / s110 / n0 / n100 / n250, each {fill, pnl1 {x10..x400} at
//                  1 SOL, pnl at the size}
//   gd_try_land    each copy's landing (res ok / cap / deadline / ata_exists / failed / unseen; slots_after, same_slot, tx_behind)
//   gd_fill / gd_exit / gd_sell_land / gd_position   the live position (net = the events' SOL in / out and every fee / tip paid)
//   gd_status      every minute (the engine's own counters; the feed)   gd_budget   a budget hit (back to log)
//   run_end.dip67  the engine's totals
// The STAGE 0 / 1 pass lines of the spec (DESIGN.md) are reading aids, not the engine's: it stops only on its budgets.

import (
	"encoding/json"
	"fmt"
	"sort"
	"strings"
)

type d67Row struct {
	n          int64
	sum1, sumS float64 // at 1 SOL / at the size, the +exit mark
	days       map[string]float64
}

type d67Acc struct {
	trig, pass, would, fired, waitExp, ds3, ds3n int64
	why, notSent, res, exits                      map[string]int64
	trigDays                                      map[string]int64
	papers                                        int64
	rows                                          map[string]*d67Row
	paperByID                                     map[int64]float64 // n0 at the size, the +exit mark (stage 1's "paper of the same events")
	fills, same                                   int64
	behind, nextIdx, slotsAfter                   []int64
	pos, wins                                     int64
	net, failedFees, paperFilled                  int64
	filledIDs                                     map[int64]bool
	sellOK, sellFail                              int64
	budget                                        string
	status, end                                   map[string]any
	t0, t1                                        int64
	exitH                                         string
}

func (D *D52Acc) d67a() *d67Acc {
	if D.d67 == nil {
		D.d67 = &d67Acc{why: map[string]int64{}, notSent: map[string]int64{}, res: map[string]int64{}, exits: map[string]int64{}, trigDays: map[string]int64{},
			rows: map[string]*d67Row{}, paperByID: map[int64]float64{}, filledIDs: map[int64]bool{}, exitH: "x100"}
	}
	return D.d67
}

func d67Day(o map[string]any) string {
	t, ok := numOf(o["t"])
	if !ok || t <= 0 {
		return ""
	}
	s := int64(t/1e9) + 5*3600
	return fmt.Sprintf("%d", s/86400)
}

// d67Feed: the gd_* records (consumed: no other block reads them).
func (D *D52Acc) d67Feed(ev, line []byte) bool {
	if len(ev) < 4 || string(ev[:3]) != "gd_" {
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return true
	}
	A := D.d67a()
	if t, ok := numOf(o["t"]); ok && t > 0 {
		if A.t0 == 0 || int64(t) < A.t0 {
			A.t0 = int64(t)
		}
		if int64(t) > A.t1 {
			A.t1 = int64(t)
		}
	}
	i64 := func(k string) int64 { x, _ := numOf(o[k]); return int64(x) }
	switch string(ev) {
	case "gd_trigger":
		A.trig++
		if p, _ := o["pass"].(bool); p {
			A.pass++
			A.trigDays[d67Day(o)]++
			if x, ok := numOf(o["slots_after_mig"]); ok {
				A.ds3n++
				if x <= 3 {
					A.ds3++
				}
			}
		} else if w, _ := o["why"].(string); w != "" {
			A.why[w]++
			if w == "wait_expired" {
				A.waitExp++
			}
		}
		if w, _ := o["would_fire"].(bool); w {
			A.would++
		}
		if f, _ := o["fired"].(bool); f {
			A.fired++
		}
		if ns, _ := o["not_sent"].(string); ns != "" {
			A.notSent[ns]++
		}
	case "gd_paper":
		A.papers++
		id := i64("id")
		day := ""
		for _, r := range sliceOf(o["rows"]) {
			m := mapOf(r)
			if m == nil {
				continue
			}
			name, _ := m["row"].(string)
			if f, _ := m["fill"].(bool); !f {
				continue
			}
			R := A.rows[name]
			if R == nil {
				R = &d67Row{days: map[string]float64{}}
				A.rows[name] = R
			}
			p1, _ := numOf(mapOf(m["pnl1"])[A.exitH])
			ps, _ := numOf(mapOf(m["pnl"])[A.exitH])
			R.n++
			R.sum1 += p1
			R.sumS += ps
			R.days[day] += p1
			if name == "n0" {
				A.paperByID[id] = ps
			}
		}
	case "gd_try_land":
		r, _ := o["res"].(string)
		k, _ := o["kind"].(string)
		A.res[k+":"+r]++
	case "gd_fill":
		A.fills++
		A.filledIDs[i64("id")] = true
		if s, _ := o["same_slot"].(bool); s {
			A.same++
			A.behind = append(A.behind, i64("tx_behind"))
		} else if _, ok := numOf(o["slot"]); ok {
			A.nextIdx = append(A.nextIdx, i64("idx"))
		}
		if hs, ok := numOf(o["his_slot"]); ok {
			s, _ := numOf(o["slot"])
			A.slotsAfter = append(A.slotsAfter, int64(s-hs))
		}
	case "gd_exit":
		if w, _ := o["why"].(string); w != "" {
			A.exits[w]++
		}
	case "gd_sell_land":
		A.sellOK++
	case "gd_position":
		if f, _ := o["filled"].(bool); f {
			A.pos++
			if n := i64("net"); n > 0 {
				A.wins++
			}
		}
		A.net += i64("net")
		A.failedFees += i64("failed_fees")
		A.sellFail += i64("sell_fail")
	case "gd_budget":
		A.budget, _ = o["why"].(string)
	case "gd_status":
		A.status = o
	}
	return true
}

func sliceOf(v any) []any { s, _ := v.([]any); return s }

// d67End: run_end.dip67 (the engine's totals).
func (D *D52Acc) d67End(o map[string]any) {
	for _, src := range []map[string]any{o, mapOf(o["presend_live"])} {
		if m := mapOf(src["dip67"]); m != nil {
			D.d67a().end = m
		}
	}
}

func d67Med(v []int64) string {
	if len(v) == 0 {
		return "-"
	}
	s := append([]int64(nil), v...)
	sort.Slice(s, func(i, j int) bool { return s[i] < s[j] })
	return IC(s[len(s)/2])
}

// secD67: the GRAD-DUMP block (nil: no gd record / key).
func (D *D52Acc) secD67() *D43Section {
	A := D.d67
	_, keyed := D.ctl["gd"]
	if A == nil && !keyed {
		return nil
	}
	if A == nil {
		A = (&D52Acc{}).d67a()
	}
	s := &D43Section{Key: "d67", Title: "GD (dip67 grad-dump: buy behind the fleet's pool sell after a graduation; PumpSwap)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	st := A.status
	mode := "off"
	if c, ok := D.ctl["gd"]; ok && c.Val != "" {
		mode = c.Val
	}
	if m, ok := st["mode"].(string); ok && m != "" {
		mode = m
	}
	l := "GD " + upper(mode)
	if h, _ := st["held"].(bool); h {
		l += " (live HELD)"
	}
	if A.budget != "" {
		l += " BUDGET " + A.budget + " (back to log)"
		s.Tones[len(s.Lines)] = "warn"
	}
	feed := mapOf(st["feed"])
	if feed != nil {
		up, _ := feed["up"].(bool)
		rx, _ := numOf(feed["rx"])
		fwd, _ := numOf(feed["fwd"])
		dr, _ := numOf(feed["drop"])
		fs := "up"
		if !up {
			fs = "DOWN"
			s.Tones[len(s.Lines)] = "warn"
		}
		if ls, ok := numOf(feed["last_s"]); ok {
			fs += fmt.Sprintf(" (last %.1f s)", ls)
		}
		l += sep + "feed " + fs + " rx " + IC(int64(rx)) + " fwd " + IC(int64(fwd))
		if dr > 0 {
			l += " DROPPED " + IC(int64(dr))
		}
	}
	core := mapOf(st["core"])
	if core != nil {
		g, _ := numOf(core["grads"])
		fsl, _ := numOf(core["fleet_sells"])
		l += sep + "graduations followed " + IC(int64(g)) + ", fleet pool sells " + IC(int64(fsl))
	}
	hours := float64(A.t1-A.t0) / 3.6e12
	perDay := 0.0
	if hours > 0.5 {
		perDay = float64(A.pass) / hours * 24
	}
	l += sep + "triggers " + IC(A.trig) + " pass " + IC(A.pass)
	if perDay > 0 {
		l += fmt.Sprintf(" (%.1f / day)", perDay)
	}
	if len(A.why) > 0 {
		l += " | not passed " + flatCounts(A.why)
	}
	s.Lines = append(s.Lines, l)
	// stage 0: the spec's pass lines
	share := func(a, b int64) string {
		if b == 0 {
			return "-"
		}
		return fmt.Sprintf("%.0f%%", 100*float64(a)/float64(b))
	}
	row := func(k string) (string, float64, int64) {
		R := A.rows[k]
		if R == nil || R.n == 0 {
			return k + " -", 0, 0
		}
		m := R.sum1 / float64(R.n)
		return fmt.Sprintf("%s %s fills mean %+.1f%%", k, IC(R.n), 100*m), m, R.n
	}
	n0s, _, _ := row("n0")
	n100s, n100m, n100n := row("n100")
	n250s, _, _ := row("n250")
	pres, _, _ := row("pre")
	pdays, pdn := 0, 0
	if R := A.rows["n100"]; R != nil {
		for d, v := range R.days {
			if d == "" {
				continue
			}
			pdn++
			if v > 0 {
				pdays++
			}
		}
	}
	l = "  STAGE 0 (log): events/day " + fmt.Sprintf("%.1f", perDay) + " (pass >= 20)" + sep + "his sell <= 3 slots after the migration " + share(A.ds3, A.ds3n) + " (pass >= 85%)" +
		sep + "paper 1 SOL, exit +100: " + n0s + " | " + n100s + " (pass >= +3%) | " + n250s + " | " + pres
	if pdn > 0 {
		l += fmt.Sprintf(" | n100 days positive %d/%d", pdays, pdn)
	}
	if n100n >= 20 && n100m < 0.03 {
		s.Tones[len(s.Lines)] = "warn"
	}
	s.Lines = append(s.Lines, l)
	// live: the paper of the same events (n0 at the size, the +exit mark) of the filled triggers
	A.paperFilled = 0
	for id := range A.filledIDs {
		if p, ok := A.paperByID[id]; ok {
			A.paperFilled += int64(p * 1e9)
		}
	}
	if A.fired > 0 || A.fills > 0 || mode == "live" {
		sameS := share(A.same, A.fills)
		l = "  LIVE: would-fire " + IC(A.would) + " fired " + IC(A.fired) + " fills " + IC(A.fills) + sep + "landing: same slot " + sameS + " (stage 1 pass >= 35%), tx behind his sell median " +
			d67Med(A.behind) + sep + "next-slot block index median " + d67Med(A.nextIdx) + " (or <= 150)" + sep + "slots after his sell median " + d67Med(A.slotsAfter)
		if len(A.notSent) > 0 {
			l += sep + "not sent " + flatCounts(A.notSent)
		}
		s.Lines = append(s.Lines, l)
		l = "  copies " + flatCounts(A.res) + sep + "positions " + IC(A.pos) + " wins " + IC(A.wins) + " REALIZED " + SolS(A.net) + " (paper n0 of the same fills " + SolS(A.paperFilled) + ")" +
			sep + "failed fees " + SolS(A.failedFees) + sep + "exits " + flatCounts(A.exits) + sep + "sells landed " + IC(A.sellOK) + ", failed " + IC(A.sellFail)
		if A.net < -150000000 || A.sellFail >= 3 {
			s.Tones[len(s.Lines)] = "warn"
			l += " | STAGE 1 STOP RULE (-0.15 SOL or 3 failed sells)"
		}
		s.Lines = append(s.Lines, l)
	}
	rows := &JObj{}
	for _, k := range []string{"pre", "s30", "s110", "n0", "n100", "n250"} {
		if R := A.rows[k]; R != nil {
			rows.Set(k, (&JObj{}).Set("fills", R.n).Set("sum1", R.sum1).Set("sum", R.sumS))
		}
	}
	J.Set("mode", mode).Set("triggers", A.trig).Set("pass", A.pass).Set("per_day", perDay).Set("why", A.why).Set("ds3", A.ds3).Set("ds3_n", A.ds3n).Set("papers", A.papers).Set("paper", rows).
		Set("would", A.would).Set("fired", A.fired).Set("fills", A.fills).Set("same_slot", A.same).Set("res", A.res).Set("not_sent", A.notSent).Set("positions", A.pos).Set("wins", A.wins).
		Set("realized", A.net).Set("paper_same_fills", A.paperFilled).Set("failed_fees", A.failedFees).Set("exits", A.exits).Set("sells_ok", A.sellOK).Set("sell_fail", A.sellFail).Set("budget", A.budget)
	if len(A.end) > 0 {
		s.Lines = append(s.Lines, "engine's run_end dip67: "+joinS(flatKV(A.end, ""), ", "))
	}
	return s
}

func flatCounts(m map[string]int64) string {
	ks := make([]string, 0, len(m))
	for k := range m {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	var b strings.Builder
	for i, k := range ks {
		if i > 0 {
			b.WriteString(" ")
		}
		b.WriteString(k + " " + IC(m[k]))
	}
	return b.String()
}
