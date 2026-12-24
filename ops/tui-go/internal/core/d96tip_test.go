package core

import (
	"os"
	"strings"
	"testing"
)

func st96(tips string) string {
	return `{"ev":"sp1_status","name":"SEND PLAN","mode":"live","asked":"live","held":false,"budget":false,"ab":"off","fee_cap":0.3,"extra":0.0021,"saved":0.0107,"dump_pct":8.5,"near_slots":0.04,` +
		`"plans":[{"side":"A","tag":"harmtip@11223344","sha256":"1122","err":null,"plan":{}}],` +
		`"by_plan":[` + t94("700", "50", "25", "6", "4", "0.0036", "0.05", `,"grp":"plan","plan":"harmtip@11223344"`) + `],` +
		`"steps":[` + t94("150", "30", "13", "4", "1", "0.0008", "-0.02", `,"grp":"plan","plan":"harmtip@11223344","lt":"harmonic","price":1000,"late":false,"tip":20000`) + `,` +
		t94("350", "40", "3", "0", "0", "0.0018", "0.0", `,"grp":"plan","plan":"harmtip@11223344","lt":"harmonic","price":1000,"late":false`) + `]` + tips + `,"t":1798100000000000000}`
}

const tips96 = `,"tips":{"keys":{"tip_cap":500000,"tip_ab":"tries","tip_min_floors":6,"tip_lane_min":30,"tip_lane_gap":0.1,"tip_lane_z":3.0},"paid":0.00052,"fills":2,"max":500000,"tries":350,"floors":{"6":300,"8":50},"floors_dropped":600,` +
	`"not_carried":{"few_floors":3,"lane_stopped":12},"stopped":["speedlanding-ps"],"lanes":[` +
	`{"lane":"flashblock-ps","lt":"harmonic","untipped":{"n":200,"accepted":200,"refused":0,"no_answer":0,"unseen":2},"tipped":{"n":60,"accepted":57,"refused":3,"no_answer":0,"unseen":3}},` +
	`{"lane":"helius-ps","lt":"harmonic","untipped":{"n":20,"accepted":20,"refused":0,"no_answer":0,"unseen":0},"tipped":{"n":0,"accepted":0,"refused":0,"no_answer":0,"unseen":0}}]}`

func TestD96TipLines(t *testing.T) {
	base := `{"ev":"run_start","t":1797957800000000000}`
	lane := `{"ev":"sp1_tip_lane","lane":"speedlanding-ps","stopped":true,"lt":"harmonic","tipped":{"n":30},"untipped":{"n":200},"share_tipped":0.5,"share_untipped":0.01,"z":9.9,"t":1}`
	txt, sec, _, _ := d90Text(t, []string{base, lane, st96(tips96)}, "d94sp1")
	for _, w := range []string{
		"harmonic   1,000 + tip 20,000    PLAN harmtip@11223344", "harmonic   1,000                 PLAN harmtip@11223344", "tries 150, in a dump's slot 34, right behind it 13 (38.2 %), fills 1",
		"JITO TIPS", "paid by fills 0.000520 in 2 fills", "tries with one 350", "at most 500,000 lamports a try", "RANK TEST: every second try without",
		"floors on those tries: 8 x 50, 6 x 300; floors dropped in all 600", "planned tips NOT carried: few_floors 3, lane_stopped 12",
		"flashblock-ps        harmonic  tipped 60 (accepted 95.0 %, refused 3, no answer 0, unseen 5.0 %) | without 200 (accepted 100.0 %, refused 0, no answer 0, unseen 1.0 %)",
		"NO JITO TIP on speedlanding-ps any more: 50.0 % of 30 tipped tries refused or never seen, 1.0 % of the others",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "helius") || len(sec.Tones) != 1 {
		t.Errorf("a lane without a tipped try, or the tones %v:\n%s", sec.Tones, txt)
	}
	if v, ok := sec.JSON.Get("tips"); !ok || v == nil {
		t.Errorf("no tips in the JSON")
	}
	// a plan without a tip: dip94's block, not one character more
	a, _, _, _ := d90Text(t, []string{base, strings.Replace(st96(""), `,"tip":20000`, "", 1)}, "d94sp1")
	if strings.Contains(strings.ToLower(a), "tip") && strings.Contains(a, "JITO") || !strings.Contains(a, "harmonic   1,000         PLAN") {
		t.Errorf("changed without a tip:\n%s", a)
	}
}

// the engine's own status line (dip96_tip_money writes it to $DIP96_STATUS)
func TestD96EngineRecord(t *testing.T) {
	f := os.Getenv("DIP96_STATUS")
	if f == "" {
		t.Skip("no DIP96_STATUS")
	}
	b, err := os.ReadFile(f)
	if err != nil {
		t.Fatal(err)
	}
	txt, _, _, _ := d90Text(t, append([]string{`{"ev":"run_start","t":1797957800000000000}`}, strings.Split(strings.TrimSpace(string(b)), "\n")...), "d94sp1")
	t.Log("\n" + txt)
	if !strings.Contains(txt, "paid by fills 0.001000 in 2 fills") || !strings.Contains(txt, "1,000 + tip 500,000") {
		t.Errorf("the engine's record is not read:\n%s", txt)
	}
}
