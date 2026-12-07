package mon2

import (
	"fmt"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"dipmon/internal/core"
)

func armView(b *Board, key string) *ArmView {
	for i := range b.ArmViews {
		if b.ArmViews[i].Key == key {
			return &b.ArmViews[i]
		}
	}
	return nil
}

// shadowParity: T2's paper on ARMS (the lean load) is dipmon v1's paper partition (core FiltAcc.Paper, the engine's own
// formula): its fills and net over every window, and the armed-live part = the partition's armed + sent and armed +
// nothing sent; the size is the partition's.
func shadowParity(t *testing.T, path string) {
	c1 := loadV1(path)
	P := core.BuildView(c1, -1).Paper
	c2, L2 := loadV2(path, Options{CacheDir: "off"})
	v2 := core.BuildView(c2, -1)
	b := Build(c2, v2, L2.Acc, Extras{})
	a := armView(b, "t2")
	if a == nil || !a.Shadow || !P.Any {
		t.Fatalf("%s: no T2 shadow (view %v, partition %v)", path, a != nil, P.Any)
	}
	fills := int64(P.SentN + P.SkipN + P.NoneN + P.OtherN)
	net := P.SentNet + P.SkipNet + P.NoneNet + P.OtherNet
	if a.PFills != fills || math.Abs(a.Paper-net) > 1e-9 {
		t.Fatalf("%s: paper %d fills %.9f != v1's partition %d fills %.9f", path, a.PFills, a.Paper, fills, net)
	}
	if a.PArmedN != int64(P.SentN+P.NoneN) || math.Abs(a.PArmed-(P.SentNet+P.NoneNet)) > 1e-9 {
		t.Fatalf("%s: armed live %d %.9f != v1's armed %d %.9f", path, a.PArmedN, a.PArmed, P.SentN+P.NoneN, P.SentNet+P.NoneNet)
	}
	if a.PaperSize != P.Size {
		t.Fatalf("%s: paper size %v != %v", path, a.PaperSize, P.Size)
	}
	if a.PMatch > a.PArmedN || len(a.PaperPts) == 0 || !a.HasPaper || a.PaperWhy == "" {
		t.Fatalf("%s: matched %d of armed %d, %d points", path, a.PMatch, a.PArmedN, len(a.PaperPts))
	}
	t.Logf("%s: T2 paper %d windows, %d fills %+.4f, armed live %d %+.4f, live filled %d = v1's partition", filepath.Base(path),
		a.PaperN, a.PFills, a.Paper, a.PArmedN, a.PArmed, a.PMatch)
}

func TestShadowParityFixture(t *testing.T) { shadowParity(t, fixture(t, t.TempDir())) }

func TestShadowParityLocal(t *testing.T) {
	for _, p := range localRuns(t) {
		shadowParity(t, p)
	}
}

// the re-arm paper from an observatory file: row c's live exit at the size nearest the live one, the costs taken off,
// each window matched to the live re-arm arm on its dump and that arm's fill
func TestRearmPaper(t *testing.T) {
	dir := t.TempDir()
	journal := filepath.Join(dir, "dip_ams_r9.jsonl")
	t0 := int64(1796650000e9)
	j := []string{
		`{"ev":"run_start","t":` + fmt.Sprint(t0) + `}`,
		`{"ev":"presend_live_arm","w":1,"kind":"rearm","mint":"M1","dump":{"sig":"S1","seller":"X","pct":7.0,"slot":5}}`,
		`{"ev":"presend_live_fill","w":1,"kind":"rearm","mint":"M1","t":` + fmt.Sprint(t0+2e9) + `}`,
		`{"ev":"presend_live_arm","w":2,"kind":"rearm","mint":"M2","dump":{"sig":"S2","seller":"Y","pct":8.0,"slot":9}}`,
		`{"ev":"presend_live_arm","w":3,"trig":{"sig":"S3","mint":"M3","wallet":"Z"}}`, // a T2 arm: never a re-arm match
	}
	if err := os.WriteFile(journal, []byte(strings.Join(j, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	win := func(sig, mint string, dt int64, live65 *float64, tries int) string {
		fill := "null"
		if live65 != nil {
			fill = fmt.Sprintf(`{"px":{"0.40":{"live":1.0,"t200":2.0},"0.65":{"live":%v,"t200":9.0},"1.00":{"live":3.0}}}`, *live65)
		}
		return fmt.Sprintf(`{"arm":{"slot":1,"t":%d},"dump":{"sig":"%s","t":%d},"ev":"rearm_window","mint":"%s","rows":{"a":{"fill":null},"b":{"fill":null},"c":{"fill":%s,"hit":null}},"tries":{"k":8,"n":%d,"ok":%d,"refused":0},"w":1}`,
			t0+dt, sig, t0+dt-1e8, mint, fill, tries+3, tries)
	}
	p30, m10 := 30.0, -10.0
	obs := []string{`{"ev":"obs_status","rearm":{"windows":3}}`, win("S1", "M1", 1e9, &p30, 21), win("S2", "M2", 3e9, &m10, 10), win("S4", "M4", 5e9, nil, 5)}
	op := ObsPath(journal)
	if op != filepath.Join(dir, "dip_ams_r9.obs.jsonl") {
		t.Fatalf("obs path %s", op)
	}
	// no file yet: a note, no paper
	R := NewRAShadow(op)
	A := NewAcc()
	for _, l := range j {
		A.Feed(EvOf([]byte(l)), []byte(l))
	}
	R.Step(0)
	if ps, _, _, note := shadowPapers("rearm", A, Extras{RA: R}, 0.75); ps != nil || !strings.Contains(note, "no observatory file") {
		t.Fatalf("missing file: %v %q", ps, note)
	}
	if err := os.WriteFile(op, []byte(strings.Join(obs, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	R.Step(0)
	ps, size, rule, _ := shadowPapers("rearm", A, Extras{RA: R}, 0.75)
	if len(ps) != 3 || size != 0.65 || !strings.Contains(rule, "0.65") {
		t.Fatalf("windows %d size %v rule %q", len(ps), size, rule)
	}
	fee := shFeeLams / 1e9
	want := []shPaper{
		{t: t0 + 1e9, mint: "M1", v: 0.030 - shCost0 - 20*fee, fill: true, armed: true, liveFill: true},
		{t: t0 + 3e9, mint: "M2", v: -0.010 - shCost0 - 9*fee, fill: true, armed: true},
		{t: t0 + 5e9, mint: "M4", v: -5 * fee},
	}
	for i, w := range want {
		g := ps[i]
		if g.t != w.t || g.mint != w.mint || math.Abs(g.v-w.v) > 1e-12 || g.fill != w.fill || g.armed != w.armed || g.liveFill != w.liveFill {
			t.Fatalf("window %d: %+v != %+v", i, g, w)
		}
	}
	// the arm view: counts, the armed-live split, live filled, live ÷ paper at the live size
	av := &ArmView{ArmRow: ArmRow{Key: "rearm", Live: 6_000_000, HasLive: true}}
	trs := []TradeRow{{T: t0 + 2e9, Mint: "M1", Pnl: 6_000_000, HasPnl: true, Spend: 750_000_000}}
	av.shadow("rearm", trs, &core.View{}, A, Extras{RA: R}, 1)
	if av.PaperN != 3 || av.PFills != 2 || av.PWins != 1 || av.PArmedWin != 2 || av.PArmedN != 2 || av.PMatch != 1 || av.LiveSize != 0.75 {
		t.Fatalf("view %+v", av)
	}
	armed := want[0].v + want[1].v
	if math.Abs(av.PArmed-armed) > 1e-12 || !av.HasRatio || math.Abs(av.Ratio-0.006/(armed*0.75/0.65)) > 1e-9 {
		t.Fatalf("armed %.6f ratio %.4f", av.PArmed, av.Ratio)
	}
	// the file grows: only the new windows are read; a replaced file starts over
	f, _ := os.OpenFile(op, os.O_APPEND|os.O_WRONLY, 0o644)
	f.WriteString(win("S5", "M5", 7e9, &p30, 4) + "\n")
	f.Close()
	R.Step(0)
	if len(R.Wins) != 4 {
		t.Fatalf("appended: %d windows", len(R.Wins))
	}
}
