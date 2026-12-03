package core

import (
	"strings"
	"testing"
)

// dip62r: the status part and the budget line in the engine's own format (src/bin/snipe_engine/regctl.rs Reg::line, budget_check).
const d62rStatusLive = `  DIP status: tokens 10 dumps 60 in-envelope 29 picks 7 fired 3 closed 2 open 1 slot 462675083 skipped {"far_leader": 5} | REGULAR PAPER: picks 6, fills 4 (no-fill 2), exits 3, paper P&L +0.0100 SOL gross / +0.0050 net, open 1 | REGULAR KEY LIVE: size 0.200 SOL | live sent 3 fills 2 failed 1 not landed 0 | budgets: fills 2/30, failed-buy fees 0.0012/0.1000 SOL, realized -0.0123 (cap -0.1500, 2 results) | live skips {max_open 1, open_on_token 2}`

const d62rStatusTripped = `  DIP status: tokens 10 dumps 60 in-envelope 29 picks 7 fired 3 closed 3 open 0 slot 462675090 skipped {} | REGULAR PAPER: picks 8, fills 5 (no-fill 3), exits 5, paper P&L +0.0100 SOL gross / +0.0050 net, open 0 | REGULAR KEY PAPER (live HELD): size 0.200 SOL | live sent 4 fills 2 failed 2 not landed 0 | budgets: fills 2/30, failed-buy fees 0.0012/0.1000 SOL, realized -0.1523 (cap -0.1500, 3 results) | BUDGET REACHED: loss_cap`

func TestD62RStatus(t *testing.T) {
	M := NewModel(0, 100)
	feedStrs(M, append(append([]string{}, r36Start...), d62rStatusLive)...)
	if M.Bad != 0 {
		t.Fatalf("bad lines %d", M.Bad)
	}
	k := M.Sessions[0].D24.RegKey
	if !k.Has || k.Mode != "live" || k.Held || k.Size != 200_000_000 || k.Sent != 3 || k.Fills != 2 || k.Failed != 1 || k.FillsMax != 30 ||
		k.FeeUsed != 1_200_000 || k.FeeCap != 100_000_000 || k.Realized != -12_300_000 || k.LossCap != 150_000_000 || k.RzN != 2 || k.Latch != "" || k.Skips != "max_open 1, open_on_token 2" {
		t.Fatalf("reg key: %+v", k)
	}
	v := d24View(M, true)
	txt := SnapshotText(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, 200)
	for _, want := range []string{"reg mode  paper: picks 6, fills 4", "reg key   LIVE: size 0.200 SOL | REAL sent 3, fills 2, failed 1, not landed 0 | paper fills 4 (net +0.0050) | budgets: fills 2/30, failed fees 0.0012/0.1000 SOL, realized -0.0123 (cap -0.1500, 2 results)",
		"real skips {max_open 1, open_on_token 2}"} {
		if !strings.Contains(txt, want) {
			t.Fatalf("snapshot lacks %q:\n%s", want, txt)
		}
	}
	found := false
	for _, a := range v.Alerts {
		found = found || strings.Contains(a.Text, "REGULAR LIVE at 0.200 SOL")
	}
	if !found {
		t.Fatalf("no live alert: %+v", v.Alerts)
	}
	// the budget line, then the status part with the latch
	feedStrs(M, `  REGULAR LIVE BUDGET REACHED (loss_cap: realized -0.152300 SOL <= -0.150000): REGULAR goes back to PAPER by itself; an open regular position finishes its exit. To continue: raise that budget's key, write "regular": "paper", then "live"`, d62rStatusTripped)
	k = M.Sessions[0].D24.RegKey
	if k.Mode != "paper" || !k.Held || k.Latch != "loss_cap" || k.Trips != 1 || k.Skips != "" {
		t.Fatalf("tripped: %+v", k)
	}
	v = d24View(M, true)
	txt = SnapshotText(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, 200)
	if !strings.Contains(txt, "reg key   PAPER (live HELD): size 0.200 SOL") || !strings.Contains(txt, "BUDGET REACHED: loss_cap") {
		t.Fatalf("snapshot:\n%s", txt)
	}
	found = false
	for _, a := range v.Alerts {
		found = found || strings.Contains(a.Text, "REGULAR back to PAPER: budget loss_cap reached")
	}
	if !found {
		t.Fatalf("no budget alert: %+v", v.Alerts)
	}
}

// a run without the part (dip62q): no reg key line, no alert, no JSON key
func TestD62RAbsent(t *testing.T) {
	M := NewModel(0, 100)
	feedStrs(M, append(append([]string{}, r36Start...), r36Status)...)
	if M.Sessions[0].D24.RegKey.Has {
		t.Fatalf("reg key without the part")
	}
	v := d24View(M, true)
	txt := SnapshotText(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, 200)
	if strings.Contains(txt, "reg key") {
		t.Fatalf("reg key line:\n%s", txt)
	}
	for _, a := range v.Alerts {
		if strings.Contains(a.Text, "REGULAR") {
			t.Fatalf("alert %q", a.Text)
		}
	}
}
