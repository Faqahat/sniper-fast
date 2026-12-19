package core

// dip83 PATH0 (engine dip83, dipmon-go-75): the twin test's new keys and measures, shown INSIDE the TWIN TEST block (d80.go) only when the
// run wrote any dip83 data (a dip83 ledger-mode record of an rtwin_* key, or a pair whose twins carry pos_after_trigger_trades): a run
// without them renders exactly as dipmon-go-74c.
//   presend_live_ledger_mode {"dip83": {..}}   the rtwin dip83 keys (deadline slack, slip mode / gate, parallel writes, cell X, rtwin_x)
//   rtwin_pair.sides[i].pos_after_trigger_trades {trades, buys, partial, contest {ok_buys, ok_sells, failed, wallets, contested}}
//   rtwin_pair.sides[i].recipe.slip_mode       "gate" -> the gate's fills (landed) vs fails (landed failed) vs unseen
// Contested = >= 3 rival txs (ok buys + sells on the engine's executed feed) between the trigger and our landing.

import (
	"bytes"
	"encoding/json"
	"sort"
	"strconv"
	"strings"
)

var d83DipKey = []byte(`"dip83"`)

type d83Cell struct {
	pos     [2][2][]int64 // [side][contested 0/1] trades ahead per landed twin
	pnl     [2]int64      // pair round trip by contested (either landed twin's window)
	pairs   [2]int64
	partial int64
}

type d83Acc struct {
	keys     map[string]any
	refused  int64
	lastRef  string
	cells    map[string]*d83Cell
	gate     map[string]int64 // landed / landed_failed / unseen of gate twins
	gateErr  map[string]int64
	any      bool
}

func (A *d80Acc) d83a() *d83Acc {
	if A.d83 == nil {
		A.d83 = &d83Acc{keys: map[string]any{}, cells: map[string]*d83Cell{}, gate: map[string]int64{}, gateErr: map[string]int64{}}
	}
	return A.d83
}

// d83Ledger: a dip83 ledger-mode record; only the twin test's keys (an LWR3 dip83 key never opens the TWIN TEST block).
func (D *D52Acc) d83Ledger(line []byte) {
	var o map[string]any
	if json.Unmarshal(line, &o) != nil {
		return
	}
	if ok, _ := o["ok"].(bool); !ok {
		k, _ := o["key"].(string)
		if !strings.HasPrefix(k, "rtwin_") {
			return
		}
		X := D.d80a().d83a()
		X.any = true
		X.refused++
		er, _ := o["err"].(string)
		X.lastRef = k + ": " + er
		return
	}
	m := mapOf(o["dip83"])
	rt := false
	for k := range m {
		if strings.HasPrefix(k, "rtwin_") {
			rt = true
		}
	}
	if !rt {
		return
	}
	X := D.d80a().d83a()
	X.any = true
	for k, v := range m {
		X.keys[k] = v
	}
}

// d83Pair: one rtwin_pair's dip83 parts.
func (A *d80Acc) d83Pair(c string, o map[string]any) {
	sides, _ := o["sides"].([]any)
	has := false
	for _, sx := range sides {
		sd := mapOf(sx)
		if sd["pos_after_trigger_trades"] != nil || mapOf(sd["recipe"])["slip_mode"] != nil {
			has = true
		}
	}
	if !has && A.d83 == nil {
		return
	}
	X := A.d83a()
	X.any = true
	C := X.cells[c]
	if C == nil {
		C = &d83Cell{}
		X.cells[c] = C
	}
	// a pair is contested when either twin's window saw >= 3 rival txs (both twins' trades ahead go to that row)
	contested := 0
	for _, sx := range sides {
		if b, _ := mapOf(mapOf(mapOf(sx)["pos_after_trigger_trades"])["contest"])["contested"].(bool); b {
			contested = 1
		}
	}
	for i, sx := range sides {
		if i > 1 {
			break
		}
		sd := mapOf(sx)
		r, _ := sd["result"].(string)
		if m, _ := mapOf(sd["recipe"])["slip_mode"].(string); m == "gate" {
			X.gate[r]++
			if r == "landed_failed" {
				e, _ := sd["err"].(string)
				if len(e) > 40 {
					e = e[:40]
				}
				X.gateErr[e]++
			}
		}
		p := mapOf(sd["pos_after_trigger_trades"])
		if p == nil {
			continue
		}
		n, ok := numOf(p["trades"])
		if !ok {
			continue
		}
		cc := contested
		if pa, _ := p["partial"].(bool); pa {
			C.partial++
		}
		C.pos[i][cc] = append(C.pos[i][cc], int64(n))
	}
	C.pairs[contested]++
	if v, ok := numOf(mapOf(o["round_trip"])["pnl"]); ok {
		C.pnl[contested] += int64(v)
	}
}

// d83Dist: n, median, share at 0, share <= 1.
func d83Dist(v []int64) string {
	if len(v) == 0 {
		return "-"
	}
	w := append([]int64(nil), v...)
	sort.Slice(w, func(i, j int) bool { return w[i] < w[j] })
	z, o := int64(0), int64(0)
	for _, x := range w {
		if x == 0 {
			z++
		}
		if x <= 1 {
			o++
		}
	}
	n := int64(len(w))
	return "n " + IC(n) + " med " + strconv.FormatInt(w[len(w)/2], 10) + " @0 " + d68Pct(z, n) + " <=1 " + d68Pct(o, n)
}

// d83Lines: the dip83 lines of the TWIN TEST block (nothing without dip83 data).
func (A *d80Acc) d83Lines(s *D43Section, J *JObj) {
	X := A.d83
	if X == nil || !X.any {
		return
	}
	sep := " " + G.Sep + " "
	j := &JObj{}
	if len(X.keys) > 0 {
		ks := make([]string, 0, len(X.keys))
		for k := range X.keys {
			ks = append(ks, k)
		}
		sort.Strings(ks)
		var parts []string
		kj := &JObj{}
		for _, k := range ks {
			b, _ := json.Marshal(X.keys[k])
			parts = append(parts, strings.TrimPrefix(k, "rtwin_")+" "+string(b))
			kj.Set(k, X.keys[k])
		}
		s.Lines = append(s.Lines, "PATH0 keys (dip83): "+strings.Join(parts, ", "))
		j.Set("keys", kj)
	}
	cells := make([]string, 0, len(X.cells))
	for c := range X.cells {
		cells = append(cells, c)
	}
	sort.Strings(cells)
	cj := &JObj{}
	for _, c := range cells {
		C := X.cells[c]
		for cc, name := range []string{"uncontested", "contested (>=3 rival txs)"} {
			if C.pairs[cc] == 0 {
				continue
			}
			s.Lines = append(s.Lines, "  "+c+" "+name+": pairs "+IC(C.pairs[cc])+sep+"trades ahead A "+d83Dist(C.pos[0][cc])+sep+"B "+d83Dist(C.pos[1][cc])+sep+"round trip "+SolS(C.pnl[cc]))
		}
		if C.partial > 0 {
			s.Lines = append(s.Lines, "  "+c+": "+IC(C.partial)+" twins seen by the land poll only (trades ahead = lower bound)")
		}
		cj.Set(c, (&JObj{}).Set("pairs_uncontested", C.pairs[0]).Set("pairs_contested", C.pairs[1]).Set("pnl_uncontested", C.pnl[0]).Set("pnl_contested", C.pnl[1]).
			Set("partial", C.partial))
	}
	if n := X.gate["landed"] + X.gate["landed_failed"] + X.gate["unseen"]; n > 0 {
		l := "position gate twins: fills " + IC(X.gate["landed"]) + sep + "fails " + IC(X.gate["landed_failed"]) + sep + "unseen " + IC(X.gate["unseen"]) +
			sep + "fill rate (of landed) " + d68Pct(X.gate["landed"], X.gate["landed"]+X.gate["landed_failed"])
		if len(X.gateErr) > 0 {
			l += sep + "fail errors: " + flatCounts(X.gateErr)
		}
		s.Lines = append(s.Lines, l)
	}
	if X.refused > 0 {
		s.Tones[len(s.Lines)] = "warn"
		s.Lines = append(s.Lines, "refused dip83 keys "+IC(X.refused)+" (last "+X.lastRef+")")
	}
	j.Set("cells", cj).Set("gate", d69J(X.gate)).Set("refused", X.refused)
	J.Set("dip83", j)
}

var _ = bytes.Contains
