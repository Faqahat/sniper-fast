package core

// dip62r (engine 12-03): the regular (M2) buys live at a small size by the control file's "regular" key, with their own budgets.
// From the text log only: the 60 s status line's "| REGULAR KEY ..." part (the engine writes it once a regular key was in the
// control file) and the "REGULAR LIVE BUDGET REACHED" line. The REAL regular fills are the run's regular buys (the "regular" line:
// fire / close records, "kind": "reg"); the paper ones are the "reg mode" line. A run without the part renders as before.

import (
	"regexp"
	"strings"
)

var rxRegKey = regexp.MustCompile(`\| REGULAR KEY (OFF|PAPER|LIVE)( \(live HELD\))?: size ([\d.]+) SOL \| live sent (\d+) fills (\d+) failed (\d+) not landed (\d+) \| budgets: fills (\d+)/(\d+), failed-buy fees ([\d.]+)/([\d.]+) SOL, realized ([-+]?[\d.]+) \(cap -([\d.]+), (\d+) results\)(?: \| BUDGET REACHED: (\w+))?(?: \| live skips \{([^}]*)\})?`)

// RegKey: the "regular" hot key's state (dip62r).
type RegKey struct {
	Has                                bool
	Mode                               string // off | paper | live
	Held                               bool   // a "live" held at paper (first read / after a budget)
	Size                               int64  // the live size (lamports)
	Sent, Fills, Failed, NotLanded     int64
	FillsMax                           int64
	FeeUsed, FeeCap, Realized, LossCap int64
	RzN                                int64
	Latch                              string // the budget that sent it back to paper
	Skips                              string // "open_on_token 2, max_open 1"
	Trips                              int64  // "REGULAR LIVE BUDGET REACHED" lines
	TripLine                           string
}

// d62rStatus reads the status line's "| REGULAR KEY" part.
func d62rStatus(d *D24Log, st string) {
	if !strings.Contains(st, "| REGULAR KEY ") {
		return
	}
	m := rxRegKey.FindStringSubmatch(st)
	if m == nil {
		return
	}
	k := &d.RegKey
	k.Has = true
	k.Mode = strings.ToLower(m[1])
	k.Held = m[2] != ""
	k.Size = mustLam(m[3])
	k.Sent, k.Fills, k.Failed, k.NotLanded = atoi(m[4]), atoi(m[5]), atoi(m[6]), atoi(m[7])
	k.FillsMax = atoi(m[9])
	k.FeeUsed, k.FeeCap, k.Realized, k.LossCap = mustLam(m[10]), mustLam(m[11]), mustLam(m[12]), mustLam(m[13])
	k.RzN = atoi(m[14])
	k.Latch, k.Skips = m[15], m[16]
}

// d62rLine: "REGULAR LIVE BUDGET REACHED (...)": true = consumed.
func d62rLine(S *Sess, st string) bool {
	if !strings.HasPrefix(st, "REGULAR LIVE BUDGET REACHED") {
		return false
	}
	S.D24.RegKey.Trips++
	S.D24.RegKey.TripLine = st
	return true
}

// d62rText: the "reg key" line (none before a regular key was in the control file).
func d62rText(d *D24Log) []string {
	k := d.RegKey
	if !k.Has && k.Trips == 0 {
		return nil
	}
	if !k.Has {
		return []string{"reg key   " + k.TripLine}
	}
	line := "reg key   " + strings.ToUpper(k.Mode)
	if k.Held {
		line += " (live HELD)"
	}
	line += ": size " + F(float64(k.Size)/LAM, 3) + " SOL | REAL sent " + Itoa(k.Sent) + ", fills " + Itoa(k.Fills) + ", failed " + Itoa(k.Failed) + ", not landed " + Itoa(k.NotLanded)
	if d.HasRegP {
		line += " | paper fills " + Itoa(d.RegP.Fills) + " (net " + FS(d.RegP.Net, 4) + ")"
	}
	line += " | budgets: fills " + Itoa(k.Fills) + "/" + Itoa(k.FillsMax) + ", failed fees " + F(float64(k.FeeUsed)/LAM, 4) + "/" + F(float64(k.FeeCap)/LAM, 4) +
		" SOL, realized " + FS(float64(k.Realized)/LAM, 4) + " (cap -" + F(float64(k.LossCap)/LAM, 4) + ", " + Itoa(k.RzN) + " results)"
	if k.Latch != "" {
		line += " | BUDGET REACHED: " + k.Latch
	}
	out := []string{line}
	if k.Skips != "" {
		out = append(out, "          real skips {"+k.Skips+"}")
	}
	return out
}

// d62rAlerts: live regular buys on; a budget sent it back to paper.
func d62rAlerts(d *D24Log, running bool, A []Alert) []Alert {
	k := d.RegKey
	if k.Latch != "" {
		A = append(A, Alert{"warn", "REGULAR back to PAPER: budget " + k.Latch + " reached (raise it, write \"regular\": \"paper\", then \"live\")"})
	} else if k.Has && k.Mode == "live" && running {
		A = append(A, Alert{"info", "REGULAR LIVE at " + F(float64(k.Size)/LAM, 3) + " SOL: fills " + Itoa(k.Fills) + "/" + Itoa(k.FillsMax)})
	}
	return A
}

// d62rJSON: the snapshot JSON's "regular_key" (absent before the part was logged).
func d62rJSON(d *D24Log, o *JObj) {
	k := d.RegKey
	if !k.Has {
		return
	}
	j := &JObj{}
	j.Set("mode", k.Mode)
	j.Set("held", k.Held)
	j.Set("size_lamports", k.Size)
	j.Set("sent", k.Sent)
	j.Set("fills", k.Fills)
	j.Set("failed", k.Failed)
	j.Set("not_landed", k.NotLanded)
	j.Set("max_fills", k.FillsMax)
	j.Set("fee_failed_lamports", k.FeeUsed)
	j.Set("fee_cap_lamports", k.FeeCap)
	j.Set("realized_lamports", k.Realized)
	j.Set("loss_cap_lamports", k.LossCap)
	j.Set("latch", optStr(k.Latch))
	o.Set("regular_key", j)
}
