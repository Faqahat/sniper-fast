package core

import (
	"strconv"
	"strings"
	"testing"
)

// a price step / a group as the engine writes it (ps94_sp1.rs Tot::json; dip94_sp1_landings_by_step prints one: "SAMPLE94")
func t94(tries, dslot, near, ahead, fills string, fee, rz string, more string) string {
	at := func(x string) int { n, _ := strconv.Atoi(x); return n }
	return `{"ahead":` + ahead + `,"dump_tries":` + strconv.Itoa(at(ahead)+at(dslot)) + `,"dump_slot":` + dslot + `,"extra":0.0,"failed":3,"fee":` + fee + `,"fills":` + fills + `,"landed":3,"near":` + near + `,"realized":` + rz + `,"realized_n":1,"saved":0.0,"slots":40,"tries":` + tries + more + `}`
}
func st94(mode, ab string, budget string, tries string) string {
	return `{"ev":"sp1_status","name":"SEND PLAN","mode":"` + mode + `","asked":"live","held":false,"budget":` + budget + `,"ab":"` + ab + `","fee_cap":0.3,"extra":0.0421,"saved":0.0007,"dump_pct":8.5,"near_slots":0.04,` +
		`"plans":[{"side":"A","tag":"dense14@e0fd85af","sha256":"e0fd","err":null,"plan":{}},{"side":"B","tag":"tries14@a5690384","sha256":"a569","err":null,"plan":{}}],` +
		`"groups":{"plan":` + t94("1280", "90", "40", "12", "6", "0.09", "0.21", "") + `,"today":` + t94("0", "0", "0", "0", "0", "0.0", "0.0", "") + `,"out":` + t94("5000", "200", "80", "30", "9", "0.05", "-0.01", "") + `},` +
		`"by_plan":[` + t94(tries, "50", "25", "6", "4", "0.0662", "0.25", `,"grp":"plan","plan":"dense14@e0fd85af"`) + `,` + t94("640", "40", "15", "6", "2", "0.0067", "-0.04", `,"grp":"plan","plan":"tries14@a5690384"`) + `],` +
		`"slot_extra_if_all_fail":{"plan":0.12,"today":0.05},"by":[],` +
		`"steps":[` + t94("457", "30", "13", "4", "1", "0.0048", "-0.02", `,"grp":"plan","plan":"dense14@e0fd85af","lt":"bam","price":50000,"late":false`) + `,` + t94("183", "20", "12", "2", "3", "0.0094", "0.27", `,"grp":"plan","plan":"dense14@e0fd85af","lt":"bam","price":420000,"late":false`) + `,` +
		t94("9", "0", "0", "0", "0", "0.0001", "0.0", `,"grp":"plan","plan":"dense14@e0fd85af","lt":"bam","price":50000,"late":true`) + `,` + t94("70", "3", "1", "0", "0", "0.001", "0.0", `,"grp":"out","plan":"","lt":"jito","price":1000,"late":false`) + `],` +
		`"loads":2,"ctl":{"changes":3,"errors":0},"t":1798100000000000000}`
}

func TestD94SendPlanBlock(t *testing.T) {
	base := `{"ev":"run_start","t":1797957800000000000}`
	recs := []string{base, `{"ev":"sp1_plan","ok":true,"side":"A","tag":"dense14@e0fd85af","t":1}`, `{"ev":"sp1_slot","w":1,"slot":5,"on":true,"t":1}`, st94("live", "ab", "false", "600"), st94("live", "ab", "false", "640")}
	txt, sec, _, _ := d90Text(t, recs, "d94sp1")
	for _, w := range []string{
		"LIVE", "odd windows plan A, even plan B", "extra try fees 0.0421 of 0.3, saved 0.0007", "plan A: dense14@e0fd85af", "plan B: tries14@a5690384",
		"PLAN dense14@e0fd85af      slots 40, tries 640, in a dump's slot 56 (right behind it 25), fills 4", "PLAN tries14@a5690384", "not covered by the plan    slots 40, tries 5,000",
		"a dump = a sell of 8.5 % or more; right behind = within 0.04 slot of it, % of the tries in its slot",
		"bam        420,000       PLAN dense14@e0fd85af      tries 183, in a dump's slot 22, right behind it 12 (54.5 %), fills 3, fees 0.0094",
		"bam        50,000 late", "source: the last sp1_status of 2 status records",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "jito") {
		t.Errorf("a step of a slot the plan does not cover:\n%s", txt)
	}
	if len(sec.Tones) != 0 {
		t.Errorf("tones %v", sec.Tones)
	}
	if v, ok := sec.JSON.Get("steps"); !ok || v == nil {
		t.Errorf("no steps in the JSON")
	}
	// the cap, a refused file: warnings; run_end's part is the last word; the ones sent as today
	txt, sec, _, _ = d90Text(t, []string{base, st94("log", "odd", "true", "5"), `{"ev":"sp1_budget","why":"sp1_fee_cap","extra":0.301,"cap":0.3,"t":1}`}, "d94sp1")
	if !strings.Contains(txt, "FEE CAP REACHED (0.301 >= 0.3): the plan is back at log") || !strings.Contains(txt, "odd windows the plan, even as today") || !strings.Contains(txt, "if every try failed: plan 0.1200, today 0.0500") || len(sec.Tones) != 1 {
		t.Errorf("cap:\n%s (tones %v)", txt, sec.Tones)
	}
	txt, _, _, _ = d90Text(t, append(recs, `{"ev":"run_end","presend_live":{"dip94_sp1":{"mode":"log","ab":"odd","fee_cap":0.3,"extra":0.05,"saved":0,"plans":[],"by_plan":[`+t94("77", "1", "1", "0", "0", "0.001", "0.0", `,"grp":"today","plan":"dense14@e0fd85af"`)+`],"groups":{},"steps":[]}},"t":2}`), "d94sp1")
	if !strings.Contains(txt, "as TODAY                   slots 40, tries 77") || !strings.Contains(txt, "source: run_end") {
		t.Errorf("run_end:\n%s", txt)
	}
	txt, _, _, _ = d90Text(t, []string{base, `{"ev":"sp1_plan","ok":false,"side":"A","err":"its sha256 is 12, not 34","t":1}`}, "d94sp1")
	if !strings.Contains(txt, "no status record yet") || !strings.Contains(txt, "PLAN A NOT USABLE: its sha256 is 12, not 34") {
		t.Errorf("no status:\n%s", txt)
	}
	// no record of the part: no section
	M := d52Model(t, []string{base})
	v, _ := d52View(M)
	if R := M.D52.Report(v, M); d52Sec(R, "d94sp1") != nil || d52Sec(R, "d94fd") != nil {
		t.Errorf("a section without a record")
	}
}

func TestD94FdSellBlock(t *testing.T) {
	ex := func(pid, fd string) string {
		return `{"ev":"presend_live_exit","w":` + pid + `,"mint":"MintAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","pid":` + pid + `,"why":"time-ms","slot":100,"round":1` + fd + `,"t":1798074168546831797}`
	}
	ld := func(pid, round, late string) string {
		return `{"dec":{"ms":29.3,"slot":100,"slots":` + late + `},"ev":"presend_live_sell_land","fee":65000,"idx":119,"mint":"MintAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","pid":` + pid + `,"round":` + round + `,"slot":100,"sol":498082042,"t":1798074168576218030,"w":` + pid + `}`
	}
	fd := func(on, applies, ab string) string {
		return `,"fd_sell":{"on":` + on + `,"applies":` + applies + `,"mode":"live","tips":"one","lane":"flashblock-ps","c0":"Firedancer","c1":"Firedancer"` + ab + `}`
	}
	recs := []string{`{"ev":"run_start","t":1797957800000000000}`,
		ex("1", fd("true", "true", `,"ab":"odd"`)), ld("1", "1", "0"), ex("2", fd("false", "true", `,"ab":"even"`)), ld("2", "1", "2"), ex("3", fd("false", "false", "")), ld("3", "1", "0"),
		ex("4", fd("true", "true", `,"ab":"odd"`)), ld("4", "2", "9"), ld("4", "1", "1")}
	txt, sec, _, _ := d90Text(t, recs, "d94fd")
	for _, w := range []string{"exits 3, aimed at a plain Firedancer leader 0", "exits 4, aimed at a plain Firedancer leader 3", "sent with ONE tip  sells 2, landed 2: same slot 1, 1 later 1, 2 later 0, 3+ later 0", "as before (A/B)    sells 1, landed 1: same slot 0, 1 later 0, 2 later 1"} {
		if strings.HasPrefix(w, "exits 3") {
			if strings.Contains(txt, w) {
				t.Errorf("has %q", w)
			}
			continue
		}
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if v, ok := sec.JSON.Get("one"); !ok || v == nil {
		t.Errorf("no numbers in the JSON")
	}
}

// a status record as the ENGINE printed it (dip94_sp1_landings_by_step, the line "SAMPLE94"): every key this block reads is there
func TestD94EngineRecord(t *testing.T) {
	const rec = `{"ab":"off","asked":"log","budget":false,"by":[{"ahead":1,"arm":"t2","dump_slot":2,"extra":0.0,"failed":0,"fee":0.0,"fills":1,"grp":"plan","landed":4,"lt":"bam","near":1,"plan":"dense@c159eaf6","realized":0.031,"realized_n":1,"saved":0.0,"slots":1,"tries":4}],"by_plan":[{"ahead":1,"dump_tries":3,"dump_slot":2,"extra":0.0,"failed":0,"fee":0.0,"fills":1,"grp":"plan","landed":4,"near":1,"plan":"dense@c159eaf6","realized":0.031,"realized_n":1,"saved":0.0,"slots":1,"tries":4}],"ctl":{"changes":1,"errors":0},"dump_pct":8.5,"ev":"sp1_status","extra":0.0,"fee_cap":0.3,"groups":{"out":{"ahead":0,"dump_tries":0,"dump_slot":0,"extra":0.0,"failed":0,"fee":0.0,"fills":0,"landed":0,"near":0,"realized":0.0,"realized_n":0,"saved":0.0,"slots":0,"tries":0},"plan":{"ahead":1,"dump_tries":3,"dump_slot":2,"extra":0.0,"failed":0,"fee":0.0,"fills":1,"landed":4,"near":1,"realized":0.031,"realized_n":1,"saved":0.0,"slots":1,"tries":4},"today":{"ahead":0,"dump_tries":0,"dump_slot":0,"extra":0.0,"failed":0,"fee":0.0,"fills":0,"landed":0,"near":0,"realized":0.0,"realized_n":0,"saved":0.0,"slots":0,"tries":0}},"held":false,"loads":1,"mode":"log","name":"SEND PLAN","near_slots":0.04,"plans":[{"err":null,"plan":{"arms":{"bn1":{"bam":{"lanes":null,"prices":[[420000,14]],"tries":14},"first_slots":0,"when":"all"},"ra":{"bam":{"lanes":null,"prices":[[50000,10],[420000,4]],"tries":14},"first_slots":0,"harmonic":{"lanes":null,"prices":[[50000,14]],"tries":14},"jito":{"lanes":null,"prices":[[1000,14]],"tries":14},"when":"pass"},"rec1":{"bam":{"lanes":null,"prices":[[50000,10],[420000,4]],"tries":14},"first_slots":0,"when":"pass"},"t2":{"bam":{"lanes":"flashblock-psx9 speedlanding-psx4 astralane-psx1","prices":[[50000,10],[420000,4]],"tries":14},"first_slots":0,"harmonic":{"lanes":null,"prices":[[50000,14]],"tries":14},"jito":{"lanes":null,"prices":[[1000,14]],"tries":14},"when":"pass"}},"name":"dense"},"sha256":"c159eaf68b4f37a845ac4c54e2944c07dfffa960354c4e41a58316e6d8f3d795","side":"A","tag":"dense@c159eaf6"}],"saved":0.0,"slot_extra_if_all_fail":{"plan":0.0,"today":0.0},"steps":[{"ahead":1,"dump_tries":1,"dump_slot":0,"extra":0.0,"failed":0,"fee":0.0,"fills":0,"grp":"plan","landed":2,"late":false,"lt":"bam","near":0,"plan":"dense@c159eaf6","price":50000,"realized":0.0,"realized_n":0,"saved":0.0,"slots":0,"tries":2},{"ahead":0,"dump_tries":2,"dump_slot":2,"extra":0.0,"failed":0,"fee":0.0,"fills":1,"grp":"plan","landed":2,"late":false,"lt":"bam","near":1,"plan":"dense@c159eaf6","price":420000,"realized":0.031,"realized_n":1,"saved":0.0,"slots":1,"tries":2}],"t":1798100000000000000}`
	txt, _, _, _ := d90Text(t, []string{`{"ev":"run_start","t":1797957800000000000}`, rec}, "d94sp1")
	if strings.Contains(txt, "?") {
		t.Errorf("a key the engine does not write:\n%s", txt)
	}
	for _, w := range []string{"PLAN dense@", "bam        420,000", "tries 2, in a dump's slot 2, right behind it 1 (50.0 %), fills 1", "tries 2, in a dump's slot 1, right behind it 0 (0.0 %), fills 0"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	t.Log("\n" + txt)
}
