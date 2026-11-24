package core

// dip56 (dipmon-go-56, 11-20): WF1 = "wallet follow", a LOG-ONLY arm kind of the engine (ps56_wf1.rs: nothing is ever sent), so
// everything here is PAPER and never part of the run P&L.
//
//   presend_live_wf1_start   the configuration, the preload (wallets, build time, last slot, history) and its verdict
//   presend_live_wf1_trig    one per trigger (a listed wallet's first-crossing buy): armed / capped / not armed, the paper rows
//   presend_live_wf1_hour    counters per PKT hour: armed token-slots, would-send tries and their bill, triggers, paper fills / sums /
//                            net per row and size, coverage
//   run_end.presend_live.wf1 the engine's totals
//
// The block sums the hour records. The trigger records written after the newest hour record are counted on top for the triggers
// and the paper sums; their armed slots and bill come with the next hour record (the line says how many are pending).

import (
	"encoding/json"
	"strings"
)

var wf1Rows = []string{"5", "15", "30", "60", "next"}

type wf1Row struct {
	Fills [2]float64
	Sum   [2]float64 // lamports
	Net   [2]float64 // lamports (sum - round trips - the tries' bill), hour records only
}

type d56WF1 struct {
	hasStart                              bool
	mode                                  string
	runs                                  bool
	listed, queue                         float64
	loaded                                map[string]any
	hours                                 int64
	lastHour                              string
	lastHourT                             int64
	slots, slotsArmed, armedSlots         float64
	tries, bill                           float64
	trigArmed, trigCapped, trigUnarmed    float64
	trigOpen, candsListed                 float64
	band                                  [3]float64
	rows                                  [5]wf1Row
	cov                                   [3]float64
	maxAtOnce, capCut                     float64
	tryFee, tripFee, perSlot              float64
	// trigger records since the newest hour record
	pend                                  int64
	pTrigArmed, pTrigCapped, pTrigUnarmed float64
	pTrigOpen                             float64
	pBand                                 [3]float64
	pRows                                 [5]wf1Row
	pCov                                  [3]float64
	trigs                                 int64
	ataOK, ataNo                          float64
	other                                 *OCounter
	end                                   map[string]any
	lastT                                 int64
	// dip62: list reloads during the run (d62.go)
	reloads, reloadsRefused               int64
	reloadLast, reloadErr                 string
}

func newD56WF1() *d56WF1 { return &d56WF1{other: NewOCounter(), mode: "log"} }

func wf1RowIdx(v any) int {
	switch x := v.(type) {
	case string:
		if x == "next" {
			return 4
		}
	case float64:
		switch int(x) {
		case 5:
			return 0
		case 15:
			return 1
		case 30:
			return 2
		case 60:
			return 3
		case -1:
			return 4
		}
	}
	return -1
}

// d56Feed: one WF1 record (true: consumed).
func (D *D52Acc) d56Feed(ev string, line []byte) bool {
	switch ev {
	case "presend_live_wf1_start", "presend_live_wf1_trig", "presend_live_wf1_hour":
	default:
		return false
	}
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		D.bad++
		return true
	}
	if D.wf1 == nil {
		D.wf1 = newD56WF1()
	}
	w := D.wf1
	t, _ := numOf(o["t"])
	if int64(t) > w.lastT {
		w.lastT = int64(t)
	}
	n := func(m map[string]any, k string) float64 { x, _ := numOf(m[k]); return x }
	switch ev {
	case "presend_live_wf1_start":
		w.hasStart = true
		if m, ok := o["mode"].(string); ok && m != "" {
			w.mode = m
		}
		w.runs, _ = o["runs"].(bool)
		w.listed = n(o, "listed")
		w.queue = n(o, "queue")
		w.loaded = mapOf(o["loaded"])
	case "presend_live_wf1_hour":
		w.hours++
		w.lastHour, _ = o["hour_pkt"].(string)
		w.lastHourT = int64(t)
		w.slots += n(o, "slots")
		w.slotsArmed += n(o, "slots_armed")
		w.armedSlots += n(o, "armed_slots")
		w.tries += n(o, "tries")
		w.bill += n(o, "bill")
		w.trigArmed += n(o, "trig_armed")
		w.trigCapped += n(o, "trig_capped")
		w.trigUnarmed += n(o, "trig_unarmed")
		w.trigOpen += n(o, "trig_open_pos")
		w.candsListed += n(o, "candidates_listed")
		w.tryFee, w.tripFee, w.perSlot = n(o, "try_fee"), n(o, "trip_fee"), n(o, "tries_per_slot")
		b := mapOf(o["band15"])
		w.band[0] += n(b, "in")
		w.band[1] += n(b, "below")
		w.band[2] += n(b, "above")
		c := mapOf(o["cov"])
		w.cov[0] += n(c, "n3")
		w.cov[1] += n(c, "n5")
		w.cov[2] += n(c, "n10")
		a := mapOf(o["at_once"])
		w.maxAtOnce = max(w.maxAtOnce, n(a, "max"))
		w.capCut += n(a, "cap_cut_slots")
		if rs, ok := o["rows"].([]any); ok {
			for _, r := range rs {
				m := mapOf(r)
				i := wf1RowIdx(m["row"])
				if i < 0 {
					continue
				}
				w.rows[i].Fills[0] += n(m, "fills_035")
				w.rows[i].Fills[1] += n(m, "fills_05")
				w.rows[i].Sum[0] += n(m, "sum_035")
				w.rows[i].Sum[1] += n(m, "sum_05")
				w.rows[i].Net[0] += n(m, "net_035")
				w.rows[i].Net[1] += n(m, "net_05")
			}
		}
		// the trigger records up to this hour record are inside it now
		w.pend, w.pTrigArmed, w.pTrigCapped, w.pTrigUnarmed, w.pTrigOpen = 0, 0, 0, 0, 0
		w.pBand, w.pRows, w.pCov = [3]float64{}, [5]wf1Row{}, [3]float64{}
	case "presend_live_wf1_trig":
		w.trigs++
		w.pend++
		if k, ok := o["other_kind"].(string); ok && k != "" {
			w.other.Add(k, 1)
		}
		if a, ok := numOf(o["ata_ok"]); ok {
			if a == 1 {
				w.ataOK++
			} else {
				w.ataNo++
			}
		}
		armed, capped, open := n(o, "armed") == 1, n(o, "capped") == 1, n(o, "open_pos") == 1
		switch {
		case !armed:
			w.pTrigUnarmed++
			return true
		case capped:
			w.pTrigCapped++
			return true
		}
		w.pTrigArmed++
		for i, k := range []string{"cov3", "cov5", "cov10"} {
			w.pCov[i] += n(o, k)
		}
		if open {
			w.pTrigOpen++
			return true
		}
		switch b, _ := o["band15"].(string); b {
		case "in":
			w.pBand[0]++
		case "below":
			w.pBand[1]++
		case "above":
			w.pBand[2]++
		}
		if rs, ok := o["rows"].([]any); ok {
			for _, r := range rs {
				m := mapOf(r)
				i := wf1RowIdx(m["row"])
				if i < 0 || n(m, "fillable") != 1 {
					continue
				}
				for si, k := range []string{"paper_035", "paper_05"} {
					if v, ok := numOf(m[k]); ok {
						w.pRows[i].Fills[si]++
						w.pRows[i].Sum[si] += v
					}
				}
			}
		}
	}
	return true
}

// d56End: run_end's wf1 object.
func (D *D52Acc) d56End(o map[string]any) {
	for _, m := range []map[string]any{o, mapOf(o["presend_live"])} {
		x := mapOf(m["wf1"])
		if x == nil {
			continue
		}
		if _, ok := x["totals"]; !ok {
			continue
		}
		if D.wf1 == nil {
			D.wf1 = newD56WF1()
		}
		D.wf1.end = x
		if s, ok := x["mode"].(string); ok && s != "" {
			D.wf1.mode = s
		}
	}
}

// secWF1: the WF1 LOG block (nil: the run has no WF1 record).
func (D *D52Acc) secWF1() *D43Section {
	w := D.wf1
	if w == nil {
		return nil
	}
	s := &D43Section{Key: "paper_wf1", Title: "WF1 LOG (wallet follow, log records of kind \"wf1\": PAPER, nothing is sent, never part of the run total)", JSON: &JObj{}, Tones: map[int]string{}}
	J := s.JSON
	sep := " " + G.Sep + " "
	mode := w.mode
	if c, ok := D.ctl["wf1"]; ok && c.Val != "" {
		mode = c.Val
	}
	head := "PAPER" + sep + "mode " + strings.ToUpper(orQ(mode)) + sep + "list " + icf(w.listed) + " wallets"
	pre := "preload not named"
	if l := w.loaded; l != nil {
		arm, _ := l["arm"].(bool)
		ok, _ := l["ok"].(bool)
		why := ""
		if xs, isL := l["why"].([]any); isL {
			ss := []string{}
			for _, x := range xs {
				if t, isS := x.(string); isS {
					ss = append(ss, t)
				}
			}
			why = strings.Join(ss, "; ")
		}
		if e, isS := l["err"].(string); isS && e != "" {
			why = e
		}
		switch {
		case !arm:
			pre = "preload REFUSED (" + why + "): WF1 does not run"
			s.Tones[0] = "warn"
		case !ok:
			pre = "preload LOADED, NOT ACCEPTED (" + why + ")"
			s.Tones[0] = "warn"
		default:
			pre = "preload OK"
		}
		if hh, isN := numOf(l["hist_hours"]); isN {
			pre += sep + "history " + G0(hh) + " h"
		}
		if su, isN := numOf(l["slot_unix"]); isN && su > 0 {
			pre += sep + "its last slot at " + T12(su*1e9, false)
		}
		J.Set("preload_ok", ok).Set("preload_arm", arm)
	}
	s.Lines = append(s.Lines, head+sep+pre)
	J.Set("kind", "wf1").Set("paper", true).Set("mode", optStr(mode)).Set("listed", int64(w.listed))
	trigArmed, trigCapped, trigUnarmed, trigOpen := w.trigArmed+w.pTrigArmed, w.trigCapped+w.pTrigCapped, w.trigUnarmed+w.pTrigUnarmed, w.trigOpen+w.pTrigOpen
	l := "armed token-slots " + icf(w.armedSlots)
	if w.slots > 0 {
		l += " (" + share1(w.slotsArmed, w.slots) + " of " + icf(w.slots) + " slots had one; at once max " + icf(w.maxAtOnce) + ", the cap cut " + icf(w.capCut) + " slots)"
	}
	l += sep + "would-send tries " + icf(w.tries) + " = " + feeS(int64(w.bill))[1:] + " SOL"
	if w.tryFee > 0 {
		l += " (" + G0(w.perSlot) + " per armed token-slot at " + icf(w.tryFee) + " lamports)"
	}
	s.Lines = append(s.Lines, l)
	l = "listed buys seen " + icf(w.candsListed) + sep + "triggers on ARMED tokens " + icf(trigArmed) + " (a paper position already open: " + icf(trigOpen) + ")" + sep + "cut by the cap " + icf(trigCapped) +
		sep + "on tokens NOT armed " + icf(trigUnarmed)
	if tot := trigArmed + trigCapped + trigUnarmed; tot > 0 {
		l += sep + "the arm rule caught " + share1(trigArmed, tot) + " of the triggers"
	}
	s.Lines = append(s.Lines, l)
	band := [3]float64{w.band[0] + w.pBand[0], w.band[1] + w.pBand[1], w.band[2] + w.pBand[2]}
	if bt := band[0] + band[1] + band[2]; bt > 0 {
		s.Lines = append(s.Lines, "curve at +15 against the band: inside "+share1(band[0], bt)+" ("+icf(band[0])+")"+sep+"below "+icf(band[1])+sep+"above "+icf(band[2]))
	}
	J.Set("armed_slots", int64(w.armedSlots)).Set("slots", int64(w.slots)).Set("tries", int64(w.tries)).Set("bill", int64(w.bill)).Set("listed_buys", int64(w.candsListed)).
		Set("trig_armed", int64(trigArmed)).Set("trig_capped", int64(trigCapped)).Set("trig_unarmed", int64(trigUnarmed)).Set("trig_open_pos", int64(trigOpen)).
		Set("band15", (&JObj{}).Set("in", int64(band[0])).Set("below", int64(band[1])).Set("above", int64(band[2])))
	// the paper per row: fills, sum, net (the net of the hour records: sum - 0.0021 SOL per fill - the tries' bill)
	s.Pre = append(s.Pre, len(s.Lines))
	s.Lines = append(s.Lines, PadRight("row", 6)+PadLeft("fills 0.35", 12)+PadLeft("paper sum", 12)+PadLeft("paper net", 12)+PadLeft("fills 0.5", 12)+PadLeft("paper sum", 12)+PadLeft("paper net", 12))
	rj := []any{}
	for i, name := range wf1Rows {
		r, p := w.rows[i], w.pRows[i]
		f := [2]float64{r.Fills[0] + p.Fills[0], r.Fills[1] + p.Fills[1]}
		sum := [2]float64{r.Sum[0] + p.Sum[0], r.Sum[1] + p.Sum[1]}
		// the pending records' part of the net: their sums less their round trips (their tries' bill comes with the next hour record)
		net := [2]float64{r.Net[0] + p.Sum[0] - w.tripFee*p.Fills[0], r.Net[1] + p.Sum[1] - w.tripFee*p.Fills[1]}
		s.Pre = append(s.Pre, len(s.Lines))
		if i == 1 {
			s.Tones[len(s.Lines)] = "acc"
		}
		s.Lines = append(s.Lines, PadRight(map[bool]string{true: "next", false: "+" + name}[name == "next"], 6)+PadLeft(icf(f[0]), 12)+PadLeft(SolS(int64(sum[0])), 12)+PadLeft(SolS(int64(net[0])), 12)+PadLeft(icf(f[1]), 12)+PadLeft(SolS(int64(sum[1])), 12)+PadLeft(SolS(int64(net[1])), 12))
		rj = append(rj, (&JObj{}).Set("row", name).Set("fills_035", int64(f[0])).Set("sum_035", int64(sum[0])).Set("net_035", int64(net[0])).Set("fills_05", int64(f[1])).Set("sum_05", int64(sum[1])).Set("net_05", int64(net[1])))
	}
	J.Set("rows", rj)
	s.Lines = append(s.Lines, "paper net = paper sum - 0.0021 SOL per fill - the would-send bill (every fill caught; says nothing about the catch rate)"+sep+"the gate row is +15 at 0.35 SOL")
	cov := [3]float64{w.cov[0] + w.pCov[0], w.cov[1] + w.pCov[1], w.cov[2] + w.pCov[2]}
	if trigArmed > 0 {
		s.Lines = append(s.Lines, "coverage (the trigger wallet among the first N of the active-first order): first 3 "+share1(cov[0], trigArmed)+sep+"first 5 "+share1(cov[1], trigArmed)+sep+"first 10 "+share1(cov[2], trigArmed)+
			" (paper reference 22% / 34% / 47%)")
		J.Set("cov3", PyFloat(round6(cov[0]/trigArmed))).Set("cov5", PyFloat(round6(cov[1]/trigArmed))).Set("cov10", PyFloat(round6(cov[2]/trigArmed)))
	}
	if w.other.Len() > 0 || w.ataOK+w.ataNo > 0 {
		l := "triggers with another kind of ours on the token: "
		if w.other.Len() > 0 {
			l += counterKV(w.other)
		} else {
			l += "0"
		}
		if w.ataOK+w.ataNo > 0 {
			l += sep + "buyer's associated account in the tx (ata_ok): " + icf(w.ataOK) + " of " + icf(w.ataOK+w.ataNo)
		}
		s.Lines = append(s.Lines, l)
	}
	src := IC(w.hours) + " hour record(s)"
	if w.lastHour != "" {
		src += ", newest " + w.lastHour + " PKT"
	}
	if w.pend > 0 {
		src += sep + IC(w.pend) + " trigger record(s) since it (their paper is counted above; their armed slots and bill come with the next hour record)"
	}
	if w.hours == 0 {
		src = "NO hour record yet: armed slots and the bill are not known; triggers and paper sums from the " + IC(w.trigs) + " trigger record(s)"
	}
	s.Lines = append(s.Lines, src)
	if rl := w.d62ReloadLine(); rl != "" {
		if w.reloadsRefused > 0 {
			s.Tones[len(s.Lines)] = "warn"
		}
		s.Lines = append(s.Lines, rl)
		J.Set("reloads", w.reloads).Set("reloads_refused", w.reloadsRefused)
	}
	J.Set("hour_records", w.hours).Set("trig_records", w.trigs)
	if e := mapOf(w.end["totals"]); e != nil {
		get := func(k string) string {
			if x, ok := numOf(e[k]); ok {
				return icf(x)
			}
			return G.Dash
		}
		l := "engine's run_end: armed token-slots " + get("armed_slots") + sep + "tries " + get("tries") + sep + "triggers armed " + get("trig_armed") + " / capped " + get("trig_capped") + " / not armed " + get("trig_unarmed")
		if rs, ok := e["rows"].([]any); ok && len(rs) > 1 {
			m := mapOf(rs[1])
			f, _ := numOf(m["fills_035"])
			nt, _ := numOf(m["net_035"])
			l += sep + "+15 at 0.35: " + icf(f) + " fills, net " + SolS(int64(nt))
		}
		fed, _ := numOf(w.end["fed"])
		dr, _ := numOf(w.end["dropped"])
		l += sep + "trades fed " + icf(fed) + ", dropped " + icf(dr)
		s.Lines = append(s.Lines, l)
	}
	return s
}
