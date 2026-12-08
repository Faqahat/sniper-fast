package mon2

import (
	"bufio"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// the engine's paper arm kinds: sniper-dip70a src/paper_arms.rs table() + its unsupported lr1 / gd; dip71 adds lc
var enginePaperKinds = []string{"t2", "rearm", "sch", "mc1", "pf1", "pf2", "mh1", "hm1", "devx", "split", "bt1", "bt2", "predl7", "pd7v4", "pd7v6",
	"wf1", "gdp", "lc", "lr1", "gd"}

// every arm the monitor orders and every paper-only kind of the engine has a type; the types are the engine source's (board.go
// armType); a kind the monitor does not know is "?" (never a guess)
func TestArmTypes(t *testing.T) {
	for _, k := range append(append([]string(nil), armOrder...), enginePaperKinds...) {
		if ty := ArmType(k); ty != "P" && ty != "R" && ty != "F" {
			t.Errorf("%s: no type (%q)", k, ty)
		}
	}
	want := map[string]string{"t2": "P", "rearm": "P", "sch": "P", "mc1": "P", "pf1": "P", "pf2": "P", "mh1": "P", "hm1": "P", "devx": "P", "split": "P",
		"bt1": "P", "bt2": "P", "predl7": "P", "pd7v4": "P", "pd7v6": "P", "wf1": "P", "gdp": "P", "lc": "P", "lr1": "R", "gd": "R", "reg": "R", "mh3": "R",
		"crowdexit": "F"}
	for k, w := range want {
		if got := ArmType(k); got != w {
			t.Errorf("%s: type %s, want %s", k, got, w)
		}
	}
	for _, k := range []string{"zz9", "", "regular", "leadcopy", "GD"} {
		if got := ArmType(k); got != "?" {
			t.Errorf("unknown kind %q: type %q, want ?", k, got)
		}
	}
	for ty, w := range map[string]string{"P": "pre-send", "R": "reactive", "F": "filter", "?": "type ?", "": "type ?"} {
		if got := ArmTypeWord(ty); got != w {
			t.Errorf("ArmTypeWord(%q) = %q, want %q", ty, got, w)
		}
	}
	for k, w := range map[string]string{"gd": "GD-R", "gdp": "GD-P", "reg": "REGULAR", "lc": "LC1", "rearm": "RA", "devx": "DX1", "predl7": "PD7",
		"pf1": "PF2", "pf2": "PF2"} {
		if got := armName(k); got != w {
			t.Errorf("armName(%s) = %s, want %s", k, got, w)
		}
	}
	for _, k := range armOrder {
		if k == "crowdexit" {
			t.Error("CROWDEXIT (a filter) is in the arm order")
		}
		if k == "pf1" {
			t.Error("PF1 in the arm order: PF1 / PF2 are one row, PF2")
		}
	}
	// PF1 / PF2: one row (owner 8 Dec ~10:10 PM PKT), its control key "pf1", the trade tag PF1 reads PF2
	for k, w := range map[string]string{"pf1": "pf2", "pf2": "pf2", "mc1": "mc1", "t2": "t2", "": ""} {
		if got := armCanon(k); got != w {
			t.Errorf("armCanon(%q) = %q, want %q", k, got, w)
		}
	}
	if ctlKey("pf2") != "pf1" || tagAlias("PF1") != "PF2" || tagAlias("MC1") != "MC1" || armDesc["pf1"] != "" || armDesc["pf2"] == "" || armLines["pf2"] == "" {
		t.Error("PF2's control key / tag / desc")
	}
}

// every row on the board carries its type: the paper fixture's arms (ZZ9: a kind no monitor knows = "?"; the engine's
// "GD" = GD-R, reactive), and its rows keep their types after the sort
func TestArmTypesOnBoard(t *testing.T) {
	p := schCopy(t, paperLogFx, t.TempDir(), "131", "")
	_, b, _ := schBoard(t, p)
	if len(b.ArmViews) == 0 {
		t.Fatal("no arms")
	}
	for _, av := range b.ArmViews {
		if av.Type != ArmType(av.Key) {
			t.Errorf("%s: row type %q, map %q", av.Key, av.Type, ArmType(av.Key))
		}
	}
	for k, w := range map[string][2]string{"t2": {"T2", "P"}, "hm1": {"HM1", "P"}, "mh1": {"MH1", "P"}, "lr1": {"LR1", "R"}, "gd": {"GD-R", "R"}, "zz9": {"ZZ9", "?"}} {
		av := armView(b, k)
		if av == nil || av.Name != w[0] || av.Type != w[1] {
			t.Errorf("%s: %+v, want name %s type %s", k, av, w[0], w[1])
		}
	}
	for _, r := range b.Arms {
		if r.Type != ArmType(r.Key) {
			t.Errorf("board row %s: type %q", r.Key, r.Type)
		}
	}
}

// CROWDEXIT is a filter: FILTERS shows it (the fills it flagged; none yet: its quiet line), ARMS no more
func TestCrowdexitFiltersOnly(t *testing.T) {
	ex := `{"ev":"crowdexit_live","k":3,"n":8,"name":"CROWDEXIT","ok":true,"program":"CYBER","t":1796710900000000000,"what":"simulated"}`
	for _, fx := range []string{schLogFx, schLiveFx} {
		p := schCopy(t, fx, t.TempDir(), "128", "", ex)
		_, b, _ := schBoard(t, p)
		if armView(b, "crowdexit") != nil || armRow(b, "crowdexit") != nil {
			t.Errorf("%s: CROWDEXIT on ARMS", fx)
		}
		found := contains(b.Filters.Quiet, "CROWDEXIT") // nothing flagged yet: FILTERS' quiet line
		for _, r := range append(append([]FiltRow(nil), b.Filters.Live...), b.Filters.Log...) {
			found = found || r.Key == "crowdexit"
		}
		if !found {
			t.Errorf("%s: no CROWDEXIT on FILTERS", fx)
		}
	}
}

// regScan: an independent pass over a journal's regular paper records
type regRecs struct {
	picks, fills, nofill, exits, wins, net int64
	start                                  string
}

func regScan(t *testing.T, path string) regRecs {
	t.Helper()
	f, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var r regRecs
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	for sc.Scan() {
		var o map[string]any
		if json.Unmarshal(sc.Bytes(), &o) != nil {
			continue
		}
		switch o["ev"] {
		case "run_start":
			if s, ok := o["regular"].(string); ok {
				r.start = s
			}
		case "regular_paper_pick":
			r.picks++
		case "regular_paper_fill":
			if o["filled"] == true {
				r.fills++
			} else {
				r.nofill++
				r.net -= 500_000 // the engine's NOFILL_COST
			}
		case "regular_paper_exit":
			r.exits++
			n := int64(o["net"].(float64))
			r.net += n
			if n > 0 {
				r.wins++
			}
		}
	}
	return r
}

// REGULAR (the regular buys): its row on ARMS from the engine's paper tracker records, reactive, in the run_start's mode; not on
// NOW's arms (b.Arms); NET unchanged
func TestRegularPaper(t *testing.T) {
	p := fixture(t, t.TempDir())
	r := regScan(t, p)
	if r.picks == 0 || r.exits == 0 || r.start != "paper" {
		t.Fatalf("the fixture has no regular paper: %+v", r)
	}
	v, b, A := schBoard(t, p)
	av := armView(b, "reg")
	if av == nil {
		t.Fatal("no REGULAR row")
	}
	if av.Name != "REGULAR" || av.Type != "R" || av.Mode != "LOG" || av.HasLive || !av.HasPaper || !av.HasWould || av.Would != r.fills ||
		av.PaperN != r.picks || av.PFills != r.exits || av.PWins != r.wins || !close6(av.Paper, float64(r.net)/1e9) || av.Count != itoa(r.fills)+" would" ||
		!strings.Contains(av.PaperWhy, "regular paper tracker") || !strings.Contains(av.Setup, "paper size") || len(av.Recent) == 0 || len(av.PaperPts) == 0 {
		t.Fatalf("REGULAR: %+v (records %+v)", av, r)
	}
	if A.Reg.Picks != r.picks || A.Reg.NoFill != r.nofill || A.Reg.Exits != r.exits || A.Reg.Net != r.net {
		t.Fatalf("RegAcc %+v vs %+v", A.Reg, r)
	}
	if armRow(b, "reg") != nil {
		t.Error("REGULAR on NOW's arms")
	}
	if b.NET != v.Total {
		t.Errorf("NET %d != v1's %d", b.NET, v.Total)
	}
}

// fxEdit: the r126 fixture with every run_start's "regular" set to mode ("" = the key removed) and the regular paper records kept
// or dropped
func fxEdit(t *testing.T, mode string, keepPaper bool) string {
	t.Helper()
	dir := t.TempDir()
	src := fixture(t, filepath.Join(dir))
	b, err := os.ReadFile(src)
	if err != nil {
		t.Fatal(err)
	}
	var out []string
	for _, l := range strings.Split(strings.TrimRight(string(b), "\n"), "\n") {
		if !keepPaper && strings.Contains(l, `"ev":"regular_paper_`) {
			continue
		}
		if strings.Contains(l, `"ev":"run_start"`) {
			rep := `"regular":"` + mode + `",`
			if mode == "" {
				rep = ""
			}
			l = strings.Replace(l, `"regular":"paper",`, rep, 1)
		}
		out = append(out, l)
	}
	p := filepath.Join(dir, "dip_ams_r126.jsonl")
	if err := os.WriteFile(p, []byte(strings.Join(out, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

// REGULAR's mode from run_start (the control state / the text log say it first when they have it); no mode and no record: no row;
// a mode and no record: the row with "—" (no paper)
func TestRegularMode(t *testing.T) {
	if !strings.Contains(string(mustRead(t, fixture(t, t.TempDir()))), `"regular":"paper",`) {
		t.Skip("fixture run_start has no regular key")
	}
	for _, c := range []struct {
		mode  string
		paper bool
		want  string
		count string
	}{{"live", true, "LIVE", "0 fills · "}, {"off", true, "OFF", ""}, {"paper", false, "LOG", ""}, {"", false, "", ""}} {
		_, b, _ := schBoard(t, fxEdit(t, c.mode, c.paper))
		av := armView(b, "reg")
		if c.want == "" {
			if av != nil {
				t.Errorf("no mode, no records: a REGULAR row %+v", av)
			}
			continue
		}
		if av == nil || av.Mode != c.want || av.Type != "R" || (!c.paper && (av.HasPaper || av.HasWould)) || !strings.HasPrefix(av.Count, c.count) {
			t.Errorf("mode %q paper %v: %+v", c.mode, c.paper, av)
		}
	}
}

func mustRead(t *testing.T, p string) []byte {
	t.Helper()
	b, err := os.ReadFile(p)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

// dip71 LEADCOPY: its records make a log row "LC1" (pre-send) in lc_status's mode; its live fills (kind "lc") come through
// v1's arm kinds like every pre-send kind
func TestLeadcopyLogRow(t *testing.T) {
	ex := []string{
		`{"ev":"lc_tables","ok":true,"path":"/root/dip/lc_tables.json","leaders":["a","b"],"precursors":133,"t":1796710900000000000}`,
		`{"ev":"presend_lc_would_arm","name":"LEADCOPY","mode":"log","sid":1,"mint":"M1","t":1796710910000000000}`,
		`{"ev":"lc_status","name":"LEADCOPY","mode":"log","held":false,"would_arms":1,"t":1796710920000000000}`,
	}
	p := schCopy(t, schLogFx, t.TempDir(), "127", "", ex...)
	_, b, A := schBoard(t, p)
	av := armView(b, "lc")
	if A.LCMode != "log" || av == nil || av.Name != "LC1" || av.Type != "P" || av.Mode != "LOG" || av.Status != "3 records" || av.Desc != "leadcopy" {
		t.Fatalf("LC1: %+v (mode %q)", av, A.LCMode)
	}
}
