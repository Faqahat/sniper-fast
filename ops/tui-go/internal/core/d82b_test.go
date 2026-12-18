package core

import (
	"strings"
	"testing"
)

// dip82b (dipmon-go-74b): KESTREL's size by score. The engine's records carry "size_band" only while kestrel_size_table is set:
// the block gets one "by size" line and the JSON a "by_size" object; dip82's records (no size_band) = dipmon-go-74's block (TestD82Golden).
func TestD82bBySize(t *testing.T) {
	b0 := `"size_band":{"i":0,"min_score":-1.0,"size":0.25,"label":"b0 >=-1 0.25"}`
	b1 := `"size_band":{"i":1,"min_score":0.0,"size":0.5,"label":"b1 >=0 0.5"}`
	b2 := `"size_band":{"i":2,"min_score":3.0,"size":1.0,"label":"b2 >=3 1"}`
	recs := append(append([]string{}, d82Recs[:4]...),
		`{"dip82":{"kestrel":{"kestrel":"probe","kestrel_size_table":[[-1.0,0.25],[0.0,0.5],[3.0,1.0]]}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797500004000000000,"was":{"dip82":{"kestrel":{"kestrel":"log","kestrel_size_table":null}}}}`,
		`{"ev":"kestrel_score","mint":"M1","slot":1100,"src":"shred","pick":true,"score":-0.5,"decision":"buy","w":81,"size":0.25,`+b0+`,"legs_known":true,"mode":"probe","t":1797500005000000000}`,
		`{"ev":"kestrel_score","mint":"M2","slot":1101,"src":"shred","pick":true,"score":1.2,"decision":"buy","w":82,"size":0.5,`+b1+`,"legs_known":true,"mode":"probe","t":1797500005000000001}`,
		`{"ev":"kestrel_score","mint":"M3","slot":1102,"src":"shred","pick":true,"score":4.4,"decision":"buy","w":83,"size":1.0,`+b2+`,"legs_known":true,"mode":"probe","t":1797500005000000002}`,
		`{"ev":"kestrel_score","mint":"M4","slot":1103,"src":"shred","pick":true,"score":3.1,"decision":"max_open","size":1.0,`+b2+`,"legs_known":true,"mode":"probe","t":1797500005000000003}`,
		`{"ev":"kestrel_fill","w":81,"mint":"M1","size":0.25,"spend":0.25,`+b0+`,"trades_behind":1,"t":1797500005100000000}`,
		`{"ev":"kestrel_fill","w":82,"mint":"M2","size":0.5,"spend":0.5,`+b1+`,"trades_behind":2,"t":1797500005100000001}`,
		`{"ev":"kestrel_fill","w":83,"mint":"M3","size":1.0,"spend":1.0,`+b2+`,"trades_behind":3,"t":1797500005100000002}`,
		`{"ev":"kestrel_realized","w":81,"mint":"M1","realized":-0.02,`+b0+`,"t":1797500005600000000}`,
		`{"ev":"kestrel_realized","w":82,"mint":"M2","realized":0.05,`+b1+`,"t":1797500005600000001}`,
		`{"ev":"kestrel_realized","w":83,"mint":"M3","realized":0.31,`+b2+`,"t":1797500005600000002}`,
	)
	txt, sec, _ := d82Text(t, recs)
	for _, w := range []string{
		"by size: b0 >=-1 0.25: buys 1, fills 1, wins 0, realized -0.0200 SOL over 1 · b1 >=0 0.5: buys 1, fills 1, wins 1, realized 0.0500 SOL over 1 · b2 >=3 1: buys 1, fills 1, wins 1, realized 0.3100 SOL over 1",
		"sizes by score [[-1.0,0.25],[0.0,0.5],[3.0,1.0]] ([min_score, SOL])",
		"fills 3 ",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	js := JSONDumps(sec.JSON)
	if !strings.Contains(js, `"by_size": {`) || !strings.Contains(js, `"b2 >=3 1": {`) || !strings.Contains(js, `"realized_sol": 0.31`) {
		t.Errorf("JSON by_size:\n%s", js)
	}
	// dip82's records (no size_band): no by-size line, no by_size, the flat size
	txt, sec, _ = d82Text(t, d82Recs)
	if strings.Contains(txt, "by size") || strings.Contains(JSONDumps(sec.JSON), "by_size") || !strings.Contains(txt, "size 0.25 SOL") {
		t.Errorf("dip82 records changed the block:\n%s", txt)
	}
}
