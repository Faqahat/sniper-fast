package core

import (
	"strings"
	"testing"
)

// dip62s: the status part and the lines in the engine's own format (src/bin/snipe_engine/lr1ctl.rs Lr1::line, apply, budget_check, files).
const d62sStatusProbe = `  DIP status: tokens 10 dumps 60 in-envelope 29 picks 7 fired 3 closed 2 open 0 slot 462675083 skipped {"far_leader": 5} | REGULAR PAPER: picks 6, fills 4 (no-fill 2), exits 3, paper P&L +0.0100 SOL gross / +0.0050 net, open 0 | LR1 PROBE: triggers 2210 passes 61 would-fire 14 | paper 58 done: M0 fol8 +0.0410 cal +0.0122 SOL (49 greedy), near fol8 +0.0101 cal +0.0040 SOL (12 greedy) | probes sent 14 landed 12 not landed 1 pos p25/p50/p75 +31/+88/+190 next slot 25% | live sent 0 fills 0 failed 0 not landed 0 | budgets: fills 0/30, failed-buy fees 0.0000/0.1000, probe fees 0.0044/0.1000 SOL, realized +0.0000 (cap -0.1500, 0 results) | keys size 0.200 sel model tau 1 rule 2/5-12/nosell/45 guard 1.05 exit 1 near on cu - | model d9235625 freq 2060w | skips {far_leader 40, max_open 2} | lock: peak +0.4677, floor -0.1823 (0.6500 give-back), run PnL +0.3479`

const d62sStatusTripped = `  DIP status: tokens 10 dumps 60 in-envelope 29 picks 7 fired 3 closed 3 open 0 slot 462675090 skipped {} | LR1 LOG (probe/live HELD): triggers 3000 passes 80 would-fire 20 | paper 75 done: M0 fol8 +0.0500 cal +0.0150 SOL (60 greedy), near fol8 +0.0101 cal +0.0040 SOL (14 greedy) | probes sent 20 landed 18 not landed 1 pos p25/p50/p75 +30/+80/+170 next slot 22% | live sent 0 fills 0 failed 0 not landed 0 | budgets: fills 0/30, failed-buy fees 0.0000/0.1000, probe fees 0.0101/0.0100 SOL, realized +0.0000 (cap -0.1500, 0 results) | BUDGET REACHED: probe_fee_cap | keys size 0.200 sel model tau 1 rule 2/5-12/nosell/45 guard 1.05 exit 1 near on cu 500000 | model d9235625 freq 2060w`

func TestD62SStatus(t *testing.T) {
	M := NewModel(0, 100)
	feedStrs(M, append(append([]string{}, r36Start...),
		`  PRESEND LIVE LEDGER MODES dip62s: lr1 "off" -> "log" (/root/dip/ledger_control_r122.json) | LR1 LOG: triggers, decisions and paper recorded; nothing sent`,
		`  LR1 MODEL loaded: /root/dip/lr1_model.json ({"id":"d9235625"})`,
		`  PRESEND LIVE LEDGER MODES dip62s: lr1 "log" -> "probe" (/root/dip/ledger_control_r122.json) | LR1 PROBE: every would-fire sends a can-never-fill buy`,
		d62sStatusProbe)...)
	if M.Bad != 0 {
		t.Fatalf("bad lines %d", M.Bad)
	}
	k := M.Sessions[0].D24.LR1
	if !k.Has || k.Mode != "probe" || k.Held || k.Trig != 2210 || k.Pass != 61 || k.Would != 14 || k.PapN != 58 || k.PapFol8 != 41_000_000 || k.PapCal != 12_200_000 || k.PapAllN != 49 ||
		k.PapNearFol8 != 10_100_000 || k.PSent != 14 || k.PLanded != 12 || k.PNot != 1 || k.PosQ != "+31/+88/+190" || k.PNextPct != 25 || k.PFee != 4_400_000 || k.PFeeCap != 100_000_000 ||
		k.FillsMax != 30 || k.LossCap != 150_000_000 || k.Model != "d9235625" || k.Freq != "2060w" || k.Skips != "far_leader 40, max_open 2" || !strings.Contains(k.Keys, "sel model tau 1") || len(k.Changes) != 3 {
		t.Fatalf("lr1: %+v", k)
	}
	v := d24View(M, true)
	txt := SnapshotText(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, 200)
	for _, want := range []string{"lr1       PROBE: triggers 2210, passes 61, would-fire 14", "paper 58 done: M0 fol8 +0.0410 cal +0.0122 SOL (49 greedy)",
		"probes sent 14, landed 12 (not landed 1): position after the trigger p25/p50/p75 +31/+88/+190, next slot 25%",
		"probe fees 0.0044/0.1000 SOL", "keys: size 0.200 sel model tau 1 rule 2/5-12/nosell/45 guard 1.05 exit 1 near on cu - | model d9235625 | freq 2060w | skips {far_leader 40, max_open 2}",
		`change min 0: lr1 "log" -> "probe"`, "LR1 MODEL loaded"} {
		if !strings.Contains(txt, want) {
			t.Fatalf("snapshot lacks %q:\n%s", want, txt)
		}
	}
	found := false
	for _, a := range v.Alerts {
		found = found || strings.Contains(a.Text, "LR1 PROBE: 12 landed")
	}
	if !found {
		t.Fatalf("no probe alert: %+v", v.Alerts)
	}
	// the budget line, then the status part with the latch
	feedStrs(M, `  LR1 BUDGET REACHED (probe_fee_cap: probe fees 0.010100 SOL >= 0.010000): LR1 goes back to LOG by itself; an open LR1 position finishes its exit. To continue: raise that budget's key, write "lr1": "log", then "probe"`, d62sStatusTripped)
	k = M.Sessions[0].D24.LR1
	if k.Mode != "log" || !k.Held || k.Latch != "probe_fee_cap" || k.Trips != 1 || k.Skips != "" || !strings.Contains(k.Keys, "cu 500000") {
		t.Fatalf("tripped: %+v", k)
	}
	v = d24View(M, true)
	txt = SnapshotText(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, 200)
	if !strings.Contains(txt, "lr1       LOG (probe/live HELD)") || !strings.Contains(txt, "BUDGET REACHED: probe_fee_cap") {
		t.Fatalf("snapshot:\n%s", txt)
	}
	found = false
	for _, a := range v.Alerts {
		found = found || strings.Contains(a.Text, "LR1 back to LOG: budget probe_fee_cap reached")
	}
	if !found {
		t.Fatalf("no budget alert: %+v", v.Alerts)
	}
	js := SnapshotJSON(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, nil)
	if !strings.Contains(js, `"lr1":`) || !strings.Contains(js, `"probe_fee_cap"`) || !strings.Contains(js, `"changes":`) {
		t.Fatalf("json lacks lr1:\n%s", js)
	}
}

// a run without the part (dip62r): no lr1 line, no alert, no JSON key
func TestD62SAbsent(t *testing.T) {
	M := NewModel(0, 100)
	feedStrs(M, append(append([]string{}, r36Start...), r36Status)...)
	v := d24View(M, true)
	txt := SnapshotText(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, 200)
	if strings.Contains(txt, "lr1 ") {
		t.Fatalf("lr1 line without the part:\n%s", txt)
	}
	for _, a := range v.Alerts {
		if strings.Contains(a.Text, "LR1") {
			t.Fatalf("lr1 alert: %+v", a)
		}
	}
	if strings.Contains(SnapshotJSON(v, &Ctx{Src: &Source{Model: M, TJ: NewTail("/x"), TL: NewTail("/x")}}, nil), `"lr1"`) {
		t.Fatal("lr1 JSON key without the part")
	}
}
