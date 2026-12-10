package core

import "testing"

// dip73 (engine 12-10): (1) the DEEPLIMIT row counts only T2 tries at the deeper limit (no "kind", the TOP-LEVEL "drop" > 0.125): an
// MC1 try's nested {"mc1": {"drop": tier}} and a re-arm try never made a window "deep" (r129: 175 MC1 windows were shown, T2 ran no
// deeper limit: sniper-raskip-1210 FINDINGS 3); (2) the RA skip shadow (engine ps73_rss.rs, paper arm "rearm_skip": paper_window src
// "rearm_skip_shadow", the skip reason, the sampling rate) scores the re-arm lane's skips: the window starts at the dump slot + 3; a run
// without shadow records keeps its table (re-arm skips unscored, no FLEETSHIELD row).

func TestD73DeepLimitT2Only(t *testing.T) {
	recs := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		// a T2 try at the deeper limit (dip28: the top-level drop)
		`{"client":"AgaveBam","deadline":101,"drop":0.15,"dry":false,"ev":"presend_attempt","mint":"MintT73","n":1,"ob6":7.0,"path":"lane-a","sig":"S1","slot":100,"t":1795012350000000000,"w":5}`,
		// an MC1 try: its own tier's drop nested in "mc1" (never the deeper limit)
		`{"client":"AgaveBam","deadline":201,"dry":false,"ev":"presend_attempt","kind":"mc1","mc1":{"drop":0.2079,"first_slot":200,"size":500000000,"tier":2},"mint":"MintM73","n":1,"path":"lane-a","sig":"S2","slot":200,"t":1795012351000000000,"w":6}`,
		// a re-arm try with a top-level drop (not T2)
		`{"client":"AgaveBam","deadline":301,"drop":0.2,"dry":false,"ev":"presend_attempt","kind":"rearm","mint":"MintR73","n":1,"path":"lane-a","sig":"S3","slot":300,"t":1795012352000000000,"w":7}`,
		// a T2 try at the normal limit
		`{"client":"AgaveBam","deadline":401,"drop":0.1,"dry":false,"ev":"presend_attempt","mint":"MintU73","n":1,"path":"lane-a","sig":"S4","slot":400,"t":1795012353000000000,"w":8}`,
	}
	M := d52Model(t, recs)
	if len(M.Filt.deepW) != 1 || !M.Filt.deepW[5] {
		t.Fatalf("deep windows %v: want only the T2 window 5", M.Filt.deepW)
	}
}

func TestD73RaSkipShadow(t *testing.T) {
	base := []string{
		`{"ev":"run_start","t":1795012346000000000}`,
		`{"ev":"presend_live_skip","kind":"rearm","why":"fresh_holders","mint":"MintF73","dump":{"sig":"D1","mint":"MintF73","slot":1000,"t":1795012350000000000},"fresh":9,"t":1795012350100000000}`,
		`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_fleet_fp","mint":"MintG73","dump":{"sig":"D2","slot":2000,"t":1795012351000000000},"fleetra":{"a1":true,"a2":false,"would_skip":true,"mode":"live"},"t":1795012351100000000}`,
		`{"ev":"presend_live_skip","kind":"rearm","why":"fresh_holders","mint":"MintH73","dump":{"sig":"D3","slot":3000,"t":1795012352000000000},"t":1795012352100000000}`,
	}
	// without shadow records: the re-arm skips unscored, no FLEETSHIELD row (the table as before)
	M := d52Model(t, base)
	R := M.Filt.Report("", nil)
	for _, r := range R.Rows {
		if r.Key == "rearm_fleet_fp" {
			t.Fatalf("no shadows: no FLEETSHIELD row: %+v", r)
		}
		if r.Key == "fresh_holders" && (r.WinN+r.LoseN != 0 || r.Blocked != 2) {
			t.Fatalf("no shadows: fresh holders unscored, 2 blocked: %+v", r)
		}
	}
	// the shadows: F73 would win +0.03, G73 (FLEETSHIELD) would lose -0.02, H73 no fill chance (unscored)
	recs := append(append([]string{}, base...),
		`{"arm":"rearm_skip","e_net":30000000.0,"ev":"paper_window","f":0.6,"mint":"MintF73","mode":"log","name":"RA-SKIP","paper":"ok","sample":1.0,"skip":"fresh_holders","src":"rearm_skip_shadow","window":[1003,1023]}`,
		`{"arm":"rearm_skip","e_net":-20000000.0,"ev":"paper_window","f":0.5,"mint":"MintG73","mode":"log","name":"RA-SKIP","paper":"ok","sample":1.0,"skip":"rearm_fleet_fp","src":"rearm_skip_shadow","window":[2003,2023]}`,
		`{"arm":"rearm_skip","e_net":-60000.0,"ev":"paper_window","f":0.0,"mint":"MintH73","mode":"log","name":"RA-SKIP","paper":"ok","sample":1.0,"skip":"fresh_holders","src":"rearm_skip_shadow","window":[3003,3023]}`,
		// another arm's paper window is not a shadow
		`{"arm":"bt2","e_net":-49485.0,"ev":"paper_window","f":0.0,"mint":"MintF73","mode":"log","name":"BT2","paper":"ok","src":"dry_sender","window":[1003,1004]}`)
	M = d52Model(t, recs)
	R = M.Filt.Report("", nil)
	var fresh, fleet *FiltRow
	for i := range R.Rows {
		switch R.Rows[i].Key {
		case "fresh_holders":
			fresh = &R.Rows[i]
		case "rearm_fleet_fp":
			fleet = &R.Rows[i]
		}
	}
	if fresh == nil || fresh.Blocked != 2 || fresh.WinN != 1 || fresh.LoseN != 0 || fresh.WinSol < 0.0299 || fresh.WinSol > 0.0301 {
		t.Fatalf("fresh holders row: %+v", fresh)
	}
	if fleet == nil || fleet.Blocked != 1 || fleet.LoseN != 1 || fleet.LoseSol > -0.0199 || fleet.LoseSol < -0.0201 || fleet.Name != "FLEETSHIELD (re-arm)" {
		t.Fatalf("FLEETSHIELD row: %+v", fleet)
	}
	sh := M.Filt.RaShadows()
	if sh["fresh_holders"][0] != 2 || sh["fresh_holders"][1] != 1 || sh["rearm_fleet_fp"][0] != 1 {
		t.Fatalf("shadows by reason %v", sh)
	}
	// a sampled reason's window is weighted by 1 / sample
	M.Filt.raSh[FKey{1003, "MintF73"}] = fRaSh{net: 0.01, f: 0.5, sample: 0.1, skip: "fresh_holders"}
	if v, ok := M.Filt.raPaper(fSkip{why: "fresh_holders", mint: "MintF73", ra: true, dslot: 1000}); !ok || v < 0.0999 || v > 0.1001 {
		t.Fatalf("sampled weight %v %v", v, ok)
	}
}
