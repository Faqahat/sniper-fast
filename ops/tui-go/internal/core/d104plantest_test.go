package core

import (
	"os"
	"strings"
	"testing"
)

// dip104 PLANTEST: the monitor's SEND PLAN block on the engine's own status records for beat1.json (dip104_plantest_fee_cap writes them to
// $DIP104_STATUS): what the screen shows after the switch and after the fee cap was reached
func TestD104PlanRecord(t *testing.T) {
	f := os.Getenv("DIP104_STATUS")
	if f == "" {
		t.Skip("no DIP104_STATUS")
	}
	b, err := os.ReadFile(f)
	if err != nil {
		t.Fatal(err)
	}
	txt, _, _, _ := d90Text(t, append([]string{`{"ev":"run_start","t":1797957800000000000}`}, strings.Split(strings.TrimSpace(string(b)), "\n")...), "d94sp1")
	t.Log("\n" + txt)
	for _, w := range []string{"beat1@890bb9eb", "FEE CAP REACHED", "0.4500 of 0.45", "385,466", "389,675", "tip 2,500,000"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block does not say %q", w)
		}
	}
}
