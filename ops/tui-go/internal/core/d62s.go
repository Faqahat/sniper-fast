package core

// dip62s (engine 12-04): the LR1 arm (launch reaction: a reactive buy in a token's create slot), every setting a hot key of the
// control file ("lr1": off | log | probe | live, size, selector, tau, the L1 rule's numbers, guard, exit, near, model / frequent-wallet
// files, budgets, CU price). From the text log only: the 60 s status line's "| LR1 ..." part (the engine writes it once an LR1 key was
// in the control file: counts, paper P&L, probe landing positions, live fills, budgets, every key's value, the files in use), the
// "PRESEND LIVE LEDGER MODES dip62s:" change / refusal lines (the key history), "LR1 BUDGET REACHED", "LR1 MODEL / FREQUENT-WALLET SET"
// and "LR1 PROBE FILLED?!" lines. A run without them renders as before.

import (
	"regexp"
	"strings"
)

var rxLR1 = regexp.MustCompile(`\| LR1 (OFF|LOG|PROBE|LIVE)( \(probe/live HELD\))?: triggers (\d+) passes (\d+) would-fire (\d+) \| paper (\d+) done: M0 fol8 ([-+][\d.]+) cal ([-+][\d.]+) SOL \((\d+) greedy\), near fol8 ([-+][\d.]+) cal ([-+][\d.]+) SOL \((\d+) greedy\) \| probes sent (\d+) landed (\d+) not landed (\d+) pos p25/p50/p75 (\S+) next slot (\d+)% \| live sent (\d+) fills (\d+) failed (\d+) not landed (\d+) \| budgets: fills (\d+)/(\d+), failed-buy fees ([\d.]+)/([\d.]+), probe fees ([\d.]+)/([\d.]+) SOL, realized ([-+][\d.]+) \(cap -([\d.]+), (\d+) results\)(?: \| BUDGET REACHED: (\w+))? \| keys (size .*? cu \S+) \| model (\S+) freq (\S+)(?: \| skips \{([^}]*)\})?`)

// LR1: the arm's state (dip62s).
type LR1 struct {
	Has                            bool
	Mode                           string // off | log | probe | live
	Held                           bool
	Trig, Pass, Would              int64
	PapN, PapAllN, PapNearN        int64
	PapFol8, PapCal                int64 // greedy-accepted, all leaders (lamports)
	PapNearFol8, PapNearCal        int64 // near leaders
	PSent, PLanded, PNot           int64
	PosQ                           string // "+a/+b/+c" or "-"
	PNextPct                       int64
	Sent, Fills, Failed, NotLanded int64
	FillsMax                       int64
	FeeUsed, FeeCap, PFee, PFeeCap int64
	Realized, LossCap, RzN         int64
	Latch                          string
	Keys                           string // "size 0.200 sel model tau 1 rule 2/5-12/nosell/45 guard 1.05 exit 1 near on cu -"
	Model, Freq                    string
	Skips                          string
	Min0, Would0, MinNow           int // the log minute / would-fires at the first part, the latest part's minute (the per-day rate)
	Trips                          int64
	TripLine                       string
	Changes                        []string // the key changes / refusals / file loads, newest last (at most 12)
	FilledImpossible               int64
}

// d62sStatus reads the status line's "| LR1" part.
func (M *Model) d62sStatus(d *D24Log, st string) {
	if !strings.Contains(st, "| LR1 ") {
		return
	}
	m := rxLR1.FindStringSubmatch(st)
	if m == nil {
		return
	}
	k := &d.LR1
	if !k.Has {
		k.Min0, k.Would0 = M.LogMin, int(atoi(m[5]))
	}
	k.Has = true
	k.MinNow = M.LogMin
	k.Mode = strings.ToLower(m[1])
	k.Held = m[2] != ""
	k.Trig, k.Pass, k.Would = atoi(m[3]), atoi(m[4]), atoi(m[5])
	k.PapN = atoi(m[6])
	k.PapFol8, k.PapCal, k.PapAllN = mustLam(m[7]), mustLam(m[8]), atoi(m[9])
	k.PapNearFol8, k.PapNearCal, k.PapNearN = mustLam(m[10]), mustLam(m[11]), atoi(m[12])
	k.PSent, k.PLanded, k.PNot, k.PosQ, k.PNextPct = atoi(m[13]), atoi(m[14]), atoi(m[15]), m[16], atoi(m[17])
	k.Sent, k.Fills, k.Failed, k.NotLanded = atoi(m[18]), atoi(m[19]), atoi(m[20]), atoi(m[21])
	k.FillsMax = atoi(m[23])
	k.FeeUsed, k.FeeCap, k.PFee, k.PFeeCap = mustLam(m[24]), mustLam(m[25]), mustLam(m[26]), mustLam(m[27])
	k.Realized, k.LossCap, k.RzN = mustLam(m[28]), mustLam(m[29]), atoi(m[30])
	k.Latch, k.Keys, k.Model, k.Freq, k.Skips = m[31], m[32], m[33], m[34], m[35]
}

func (k *LR1) change(min int, s string) {
	k.Changes = append(k.Changes, "min "+Itoa(int64(min))+": "+s)
	if len(k.Changes) > 12 {
		k.Changes = k.Changes[len(k.Changes)-12:]
	}
}

// d62sLine: the dip62s lines (key changes / refusals, budget, files, an impossible probe fill): true = consumed.
func (M *Model) d62sLine(S *Sess, st string) bool {
	k := &S.D24.LR1
	switch {
	case strings.HasPrefix(st, "PRESEND LIVE LEDGER MODES dip62s: "):
		k.change(M.LogMin, strings.TrimPrefix(st, "PRESEND LIVE LEDGER MODES dip62s: "))
		return true
	case strings.HasPrefix(st, "LR1 BUDGET REACHED"):
		k.Trips++
		k.TripLine = st
		k.change(M.LogMin, st)
		return true
	case strings.HasPrefix(st, "LR1 MODEL ") || strings.HasPrefix(st, "LR1 FREQUENT-WALLET SET "):
		k.change(M.LogMin, st)
		return true
	case strings.HasPrefix(st, "LR1 PROBE FILLED"):
		k.FilledImpossible++
		k.change(M.LogMin, st)
		return true
	}
	return false
}

// perDay: n since the first part over the minutes since (none before 10 minutes)
func perDay(n int64, n0 int, min, min0 int) string {
	if min-min0 < 10 {
		return "-"
	}
	return F(float64(n-int64(n0))*1440/float64(min-min0), 0)
}

// d62sText: the "lr1" lines (none before an LR1 key was in the control file).
func d62sText(d *D24Log) []string {
	k := d.LR1
	if !k.Has && k.Trips == 0 && len(k.Changes) == 0 {
		return nil
	}
	if !k.Has {
		out := []string{"lr1       (no status part yet)"}
		for _, c := range k.Changes {
			out = append(out, "          "+c)
		}
		return out
	}
	head := "lr1       " + strings.ToUpper(k.Mode)
	if k.Held {
		head += " (probe/live HELD)"
	}
	head += ": triggers " + Itoa(k.Trig) + ", passes " + Itoa(k.Pass) + ", would-fire " + Itoa(k.Would) + " (~" + perDay(k.Would, k.Would0, k.MinNow, k.Min0) + "/day)" +
		" | paper " + Itoa(k.PapN) + " done: M0 fol8 " + FS(float64(k.PapFol8)/LAM, 4) + " cal " + FS(float64(k.PapCal)/LAM, 4) + " SOL (" + Itoa(k.PapAllN) + " greedy), near leaders fol8 " +
		FS(float64(k.PapNearFol8)/LAM, 4) + " cal " + FS(float64(k.PapNearCal)/LAM, 4) + " SOL (" + Itoa(k.PapNearN) + ")"
	out := []string{head}
	out = append(out, "          probes sent "+Itoa(k.PSent)+", landed "+Itoa(k.PLanded)+" (not landed "+Itoa(k.PNot)+"): position after the trigger p25/p50/p75 "+k.PosQ+
		", next slot "+Itoa(k.PNextPct)+"% | live sent "+Itoa(k.Sent)+", fills "+Itoa(k.Fills)+", failed "+Itoa(k.Failed)+", not landed "+Itoa(k.NotLanded))
	b := "          budgets: fills " + Itoa(k.Fills) + "/" + Itoa(k.FillsMax) + ", failed-buy fees " + F(float64(k.FeeUsed)/LAM, 4) + "/" + F(float64(k.FeeCap)/LAM, 4) +
		", probe fees " + F(float64(k.PFee)/LAM, 4) + "/" + F(float64(k.PFeeCap)/LAM, 4) + " SOL, realized " + FS(float64(k.Realized)/LAM, 4) + " (cap -" + F(float64(k.LossCap)/LAM, 4) + ", " + Itoa(k.RzN) + " results)"
	if k.Latch != "" {
		b += " | BUDGET REACHED: " + k.Latch
	}
	out = append(out, b)
	kl := "          keys: " + k.Keys + " | model " + k.Model + " | freq " + k.Freq
	if k.Skips != "" {
		kl += " | skips {" + k.Skips + "}"
	}
	out = append(out, kl)
	for _, c := range k.Changes {
		out = append(out, "          change "+c)
	}
	return out
}

// d62sAlerts: a budget sent it back to log; probe / live running; the model selector without a model; an impossible probe fill.
func d62sAlerts(d *D24Log, running bool, A []Alert) []Alert {
	k := d.LR1
	if k.FilledImpossible > 0 {
		A = append(A, Alert{"warn", "LR1 PROBE FILLED (impossible: min_out u64::MAX) x" + Itoa(k.FilledImpossible) + ": check the log"})
	}
	if k.Latch != "" {
		A = append(A, Alert{"warn", "LR1 back to LOG: budget " + k.Latch + " reached (raise it, write \"lr1\": \"log\", then \"probe\" / \"live\")"})
	} else if k.Has && running {
		switch k.Mode {
		case "live":
			A = append(A, Alert{"info", "LR1 LIVE: fills " + Itoa(k.Fills) + "/" + Itoa(k.FillsMax) + ", realized " + FS(float64(k.Realized)/LAM, 4) + " SOL"})
		case "probe":
			A = append(A, Alert{"info", "LR1 PROBE: " + Itoa(k.PLanded) + " landed, position p25/p50/p75 " + k.PosQ + ", probe fees " + F(float64(k.PFee)/LAM, 4) + "/" + F(float64(k.PFeeCap)/LAM, 4) + " SOL"})
		}
	}
	if k.Has && k.Mode != "off" && strings.Contains(k.Keys, "sel model") && (k.Model == "none" || k.Freq == "none") {
		A = append(A, Alert{"warn", "LR1 selector model with model " + k.Model + " / freq " + k.Freq + ": nothing can fire (load the files)"})
	}
	return A
}

// d62sJSON: the snapshot JSON's "lr1" (absent before the part was logged).
func d62sJSON(d *D24Log, o *JObj) {
	k := d.LR1
	if !k.Has && len(k.Changes) == 0 {
		return
	}
	j := &JObj{}
	j.Set("mode", k.Mode)
	j.Set("held", k.Held)
	j.Set("triggers", k.Trig)
	j.Set("passes", k.Pass)
	j.Set("would_fire", k.Would)
	j.Set("paper_done", k.PapN)
	j.Set("paper_m0_fol8_lamports", k.PapFol8)
	j.Set("paper_m0_cal_lamports", k.PapCal)
	j.Set("paper_near_m0_fol8_lamports", k.PapNearFol8)
	j.Set("paper_near_m0_cal_lamports", k.PapNearCal)
	j.Set("probes_sent", k.PSent)
	j.Set("probes_landed", k.PLanded)
	j.Set("probe_pos_q", k.PosQ)
	j.Set("probe_next_slot_pct", k.PNextPct)
	j.Set("live_sent", k.Sent)
	j.Set("fills", k.Fills)
	j.Set("failed", k.Failed)
	j.Set("max_fills", k.FillsMax)
	j.Set("fee_failed_lamports", k.FeeUsed)
	j.Set("fee_cap_lamports", k.FeeCap)
	j.Set("probe_fees_lamports", k.PFee)
	j.Set("probe_fee_cap_lamports", k.PFeeCap)
	j.Set("realized_lamports", k.Realized)
	j.Set("loss_cap_lamports", k.LossCap)
	j.Set("latch", optStr(k.Latch))
	j.Set("keys", k.Keys)
	j.Set("model", k.Model)
	j.Set("freq", k.Freq)
	ch := make([]any, len(k.Changes))
	for i, c := range k.Changes {
		ch[i] = c
	}
	j.Set("changes", ch)
	o.Set("lr1", j)
}
