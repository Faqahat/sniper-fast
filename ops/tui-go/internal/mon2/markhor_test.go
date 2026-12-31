package mon2

import (
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"dipmon/internal/core"
)

// REAL records of r153, cut down (internal/ui2/testdata/make_markhor_fixture.py)
const mkFx = "../ui2/testdata/markhor_r153.jsonl"

const wentLog = 1798731838680511564 // the owner's "log" of 31 Dec, 8:43 PM PKT

func mkBoard(t testing.TB, p string, o Options) (*Board, *core.View, *Loader) {
	t.Helper()
	ctx, L := loadV2(p, o)
	ctx.FixedNow = 1798732000
	v := core.BuildView(ctx, -1)
	return Build(ctx, v, L.Acc, Extras{}), v, L
}

func arm(b *Board, k string) *ArmView {
	for i := range b.ArmViews {
		if b.ArmViews[i].Key == k {
			return &b.ArmViews[i]
		}
	}
	return nil
}

// upTo: the fixture's records before t.
func upTo(t0 int64) func(string) string {
	return func(l string) string {
		var o struct{ T int64 }
		if json.Unmarshal([]byte(l), &o) == nil && o.T >= t0 {
			return ""
		}
		return l
	}
}

func hasNeed(b *Board, s string) bool {
	for _, n := range b.Needs {
		if strings.Contains(n.Text, s) {
			return true
		}
	}
	return false
}

// The pools' money: the four positions of r153, the engine's own running result, apart from NET.
func TestMarkhorPoolsMoney(t *testing.T) {
	b, v, L := mkBoard(t, edit(t, mkFx, "153", same), Options{CacheDir: "off"})
	P := L.Acc.St.Pool
	want := []int64{-512734, 44982684, 379086, 121822666}
	if len(P.Pos) != len(want) {
		t.Fatalf("%d positions", len(P.Pos))
	}
	for i, w := range want {
		if P.Pos[i].Net != w || !P.Pos[i].Done {
			t.Errorf("position %d: %d, want %d", i+1, P.Pos[i].Net, w)
		}
	}
	// the engine's run_net of the newest record that has one, read on its own
	raw, _ := os.ReadFile(mkFx)
	last := int64(0)
	afterLast := int64(0)
	for _, l := range strings.Split(string(raw), "\n") {
		var o struct {
			Ev     string
			RunNet *int64 `json:"run_net"`
		}
		if json.Unmarshal([]byte(l), &o) == nil && o.RunNet != nil {
			last = *o.RunNet
			if o.Ev == "mk2_position" {
				afterLast = last
			}
		}
	}
	if afterLast != 146155860 {
		t.Fatalf("the fixture's last position says %d", afterLast)
	}
	if P.net() != last || b.Pools != last || !b.HasPools {
		t.Errorf("pools %d / board %d, the engine's %d", P.net(), b.Pools, last)
	}
	if b.NET != v.Total || b.WithPools != v.Total+last {
		t.Errorf("NET %d (v1 %d), with pools %d", b.NET, v.Total, b.WithPools)
	}
	// NET without the pools' records is the same NET
	b2, _, _ := mkBoard(t, edit(t, mkFx, "153", func(l string) string {
		if strings.Contains(l, `"ev":"mk2_`) {
			return ""
		}
		return l
	}), Options{CacheDir: "off"})
	if b2.NET != b.NET || b2.HasPools || b2.WithPools != 0 || b2.Closed != b.Closed || b2.Wins != b.Wins {
		t.Errorf("without the pools' records: NET %d (with them %d), pools %v, closed %d / %d", b2.NET, b.NET, b2.HasPools, b2.Closed, b.Closed)
	}
	if d := b.KillDist - b2.KillDist; d != last { // the kill switch reads the wallet
		t.Errorf("kill switch distance moved by %d, want %d", d, last)
	}
}

func TestMarkhorPoolsRow(t *testing.T) {
	// back in log since 8:43 PM: the live money of 2:15 - 8:43 PM stays, the paper is that period's
	b, _, _ := mkBoard(t, edit(t, mkFx, "153", same), Options{CacheDir: "off"})
	a := arm(b, poolKey)
	if a == nil || a.Name != "MARKHOR POOLS" || a.Type != "P" || a.Mode != "LOG" || !a.Held || !a.HasLive || a.Live != b.Pools || a.LiveN != 4 || a.LiveW != 3 {
		t.Fatalf("row %+v", a)
	}
	if !hasNeed(b, "MARKHOR POOLS back to log") {
		t.Errorf("needs %v", b.Needs)
	}
	// its paper: the change of half_sol / 60 % / normal over the statuses that follow a live one with a real size, summed here apart
	raw, _ := os.ReadFile(mkFx)
	var sum, prev, whole float64
	was := false
	for _, l := range strings.Split(string(raw), "\n") {
		if !strings.Contains(l, `"ev":"mk2_status"`) || !strings.Contains(l, `"part":"pools"`) {
			continue
		}
		var o struct {
			Mode  string
			Live  *struct{ Size float64 }
			Money struct {
				Pools map[string]struct {
					At []struct{ Known, Normal float64 }
				}
			}
		}
		if err := json.Unmarshal([]byte(l), &o); err != nil {
			t.Fatal(err)
		}
		at := o.Money.Pools["half_sol"].At
		if len(at) < 2 || at[1].Known != 0.6 {
			t.Fatalf("no 60 %% entry: %+v", at)
		}
		whole = at[1].Normal
		if was {
			sum += whole - prev
		}
		prev, was = whole, o.Mode == "live" && o.Live != nil && o.Live.Size >= 0.5
	}
	if math.Abs(a.Paper-sum) > 1e-9 || !a.HasPaper || a.Own == nil || a.Own.Net != a.Paper || a.P70 != nil && a.P70.Paper != a.Paper {
		t.Errorf("paper %v, want %v", a.Paper, sum)
	}
	if whole <= sum {
		t.Errorf("whole %v, live period %v", whole, sum)
	}
	bud := map[string][2]float64{}
	for _, x := range a.Budgets {
		bud[x.Name] = [2]float64{x.Used, x.Cap}
	}
	if bud["buys in 24 h"] != [2]float64{4, 20} || bud["fees"][1] != 0.3 || math.Abs(bud["fees"][0]-0.0276) > 0.001 || bud["loss"] != [2]float64{0, 0.8} || bud["most out at once"] != [2]float64{0, 0.5} {
		t.Errorf("limits %v", bud)
	}
	// still live before that
	b, _, _ = mkBoard(t, edit(t, mkFx, "153", upTo(wentLog)), Options{CacheDir: "off"})
	if a := arm(b, poolKey); a == nil || a.Mode != "LIVE" || a.Held || a.Live != b.Pools {
		t.Errorf("before the log: %+v", a)
	}
}

func TestMarkhorTrades(t *testing.T) {
	b, _, _ := mkBoard(t, edit(t, mkFx, "153", same), Options{CacheDir: "off"})
	var got []TradeRow
	for _, r := range b.Trades {
		if r.Pool {
			got = append(got, r)
		}
	}
	if len(got) != 4 {
		t.Fatalf("%d pool trades", len(got))
	}
	r := got[0]
	if r.Kind != "MARKHOR POOLS" || r.Mint != "4fapQcJfinGf5ScBYpL12CPR7znPZ4ZpAQVF5Bbvpump" || r.Pnl != 121822666 || r.Spend != 500000000 || r.Exit != "quiet" || r.Held != 24 || math.Abs(r.Pct-24.3645332) > 1e-4 {
		t.Errorf("newest %+v", r)
	}
	for i := 1; i < len(b.Trades); i++ {
		if b.Trades[i].T > b.Trades[i-1].T {
			t.Fatal("not newest first")
		}
	}
}

func TestMarkhorOtherArms(t *testing.T) {
	b, _, _ := mkBoard(t, edit(t, mkFx, "153", same), Options{CacheDir: "off"})
	raw := lastRec(t, mkFx, "sl2_status")
	main := raw["paper"].(map[string]any)["main"].(string)
	sl2 := raw["paper"].(map[string]any)[main].(map[string]any)["all"].(map[string]any)["net"].(float64)
	sw := lastRec(t, mkFx, "sw1_status")["paper"].(map[string]any)["net"].(float64)
	for _, x := range []struct {
		k, name string
		paper   float64
	}{{"sl2", "SELLER2", sl2}, {"sw1", "SWEEP", sw}, {"mk2", "MARKHOR CURVE", math.NaN()}} {
		a := arm(b, x.k)
		if a == nil || a.Name != x.name || a.Type != "P" || a.Mode != "LOG" || a.HasLive || !a.HasPaper || a.Own == nil || len(a.PaperPts) < 10 {
			t.Fatalf("%s: %+v", x.k, a)
		}
		if !math.IsNaN(x.paper) && math.Abs(a.Paper-x.paper) > 1e-9 {
			t.Errorf("%s paper %v, want %v", x.k, a.Paper, x.paper)
		}
	}
	if a := arm(b, "mk2"); math.Abs(a.Paper-7) > 1 { // (its own line, not the pools')
		t.Errorf("curve %v", a.Paper)
	}
	s := arm(b, "sl3")
	if s == nil || s.Name != "SELLER 3" || s.Type != "P" || s.Mode != "LIVE" || len(s.Budgets) != 3 || s.Budgets[2] != (Budget{"buys in 24 h", 45, 80, ""}) {
		t.Fatalf("SELLER 3: %+v", s)
	}
	for _, r := range b.Trades {
		if r.Arm == "sl3" && r.Kind != "SELLER 3" {
			t.Errorf("tag %q", r.Kind)
		}
	}
}

// Limits, refusals, a sale that failed, a restart: records in the shapes ps122_mk2plive.rs writes.
func TestMarkhorLimits(t *testing.T) {
	at := func(b *Board, k string) string { return arm(b, k).Status }
	live := upTo(wentLog)
	b, _, _ := mkBoard(t, edit(t, mkFx, "153", live,
		`{"ev":"mk2_limit","part":"pools","why":"mk2p_fee_cap","what":"fees of failed tries 0.3000 >= 0.3000 SOL","fills":4,"fees":300000000,"realized":166671702,"open":0,"t":1798731840000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip115p":{"mk2_pools":"log"},"was":{"dip115p":{"mk2_pools":"live"}},"why":"mk2p_fee_cap: fees of failed tries 0.3000 >= 0.3000 SOL","t":1798731840100000000}`), Options{CacheDir: "off"})
	if s := at(b, poolKey); s != "back to log: its fee limit is reached" || !hasNeed(b, "MARKHOR POOLS back to log: its fee limit is reached") {
		t.Errorf("%q, %v", s, b.Needs)
	}
	b, _, _ = mkBoard(t, edit(t, mkFx, "153", same,
		`{"ev":"presend_live_ledger_mode","ok":false,"dip115p":true,"key":"mk2_pools","err":"live needs CROWDEXIT live first","kept":"log","t":1798731940000000000}`), Options{CacheDir: "off"})
	if s := at(b, poolKey); !strings.Contains(s, "live needs CROWDEXIT live first") {
		t.Errorf("refused: %q", s)
	}
	b, _, _ = mkBoard(t, edit(t, mkFx, "153", live,
		`{"ev":"mk2_position","part":"pools","n":5,"pick":1,"mint":"4fapQcJfinGf5ScBYpL12CPR7znPZ4ZpAQVF5Bbvpump","pool":"2WxhW4G1kpPYPzopvqfEfQD1Ky1YKhHrt9gLoJz9Aaxf","fill_slot":488230000,"exit":"UNSOLD","tokens":77,"sol_in":500000000,"sol_out":0,"costs":1000000,"net":-501000000,"sell_tries":21,"run_net":-361804880,"t":1798731837000000000}`), Options{CacheDir: "off"})
	if !hasNeed(b, "4fapQcJf NOT SOLD") || b.Pools != -361804880 {
		t.Errorf("unsold: %v %d", b.Needs, b.Pools)
	}
	// SELLER 3 near and at its limit
	near := `{"ev":"sl3_live_status","on":true,"held":false,"budget":null,"why":null,"caps":{"fills":73,"fees":920000000,"realized":1,"orphan":0,"buys_24h":45},"limits":{"buys_day":80,"fees":1.0,"loss":0.4,"size_cap":0.49},"t":1798731990000000000}`
	if b, _, _ = mkBoard(t, edit(t, mkFx, "153", same, near), Options{CacheDir: "off"}); !hasNeed(b, "SELLER 3 close to a limit: fees 0.920 of 1.000") {
		t.Errorf("near: %v", b.Needs)
	}
	hit := strings.Replace(strings.Replace(near, `"on":true`, `"on":false`, 1), `"budget":null`, `"budget":"sl3_fee_cap"`, 1)
	if b, _, _ = mkBoard(t, edit(t, mkFx, "153", same, hit), Options{CacheDir: "off"}); at(b, "sl3") != "back to log: its fee limit is reached" || !hasNeed(b, "SELLER 3 back to log: its fee limit is reached") || !arm(b, "sl3").Held {
		t.Errorf("hit: %q %v", at(b, "sl3"), b.Needs)
	}
	// an engine restart: the pools' result goes on, the new engine counts from 0
	raw, _ := os.ReadFile(mkFx)
	start := strings.SplitN(string(raw), "\n", 2)[0]
	b, v, L := mkBoard(t, edit(t, mkFx, "153", same, strings.Replace(start, `"t":1798580950652859090`, `"t":1798731950000000000`, 1),
		`{"ev":"mk2_land","part":"pools","kind":"buy","res":"deadline","fee":5000,"run_net":-5000,"pick":9,"t":1798731960000000000}`), Options{CacheDir: "off"})
	base := L.Acc.St.Pool.Base
	if base <= 0 || b.Pools != base-5000 || v.SideNet != -5000 {
		t.Errorf("restart: pools %d (base %d), this session %d", b.Pools, base, v.SideNet)
	}
}

// The room of the profit lock for one open pool position (while it is open the engine's reading misses it).
func TestMarkhorLockRoom(t *testing.T) {
	A := NewAcc()
	A.Sess = 0
	a := A.st().arm(poolKey)
	a.Mode, a.OutCap = "live", 0.5
	b := &Board{HasLock: true, LockDist: 467_300_000, HasKill: true, KillDist: 1_022_600_000} // the engine's line of 8:43 PM: run +0.5226, floor +0.0553
	add := func(sev, s string) { b.Needs = append(b.Needs, Need{sev, s}) }
	b.armLimits(A, add)
	if !hasNeed(b, "PROFIT LOCK") || hasNeed(b, "KILL SWITCH") {
		t.Errorf("%v", b.Needs)
	}
	b.Needs, b.LockDist = nil, 551_000_000
	if b.armLimits(A, add); len(b.Needs) != 0 {
		t.Errorf("room enough: %v", b.Needs)
	}
	b.LockDist, a.Mode = 1, "log"
	if b.armLimits(A, add); len(b.Needs) != 0 {
		t.Errorf("in log: %v", b.Needs)
	}
}

// The engine's own lock line (its log) is shown as it stands.
func TestMarkhorEngineLock(t *testing.T) {
	p := edit(t, mkFx, "153", same)
	line := "  DIP status: tokens 10 dumps 60 slot 462675083 skipped {} | lock: peak +1.0553, floor +0.0553 (1.0000 give-back), run PnL +0.5226\n"
	if err := os.WriteFile(strings.TrimSuffix(p, ".jsonl")+".log", []byte(line), 0o644); err != nil {
		t.Fatal(err)
	}
	b, v, _ := mkBoard(t, p, Options{CacheDir: "off"})
	if !v.Lock.Engine {
		t.Fatal("the status line was not read")
	}
	if !b.EngLock || b.EngPeak != 1055300000 || b.Floor != 55300000 || b.EngPnL != 522600000 || b.LockDist != 467300000 {
		t.Errorf("%+v", []int64{b.EngPeak, b.Floor, b.EngPnL, b.LockDist})
	}
}

// A snapshot made from a copy (another folder, another inode) starts the original, and reads only what is new; opening older runs does not
// push the newest run's snapshot out.
func TestSnapshotFromCopy(t *testing.T) {
	defer func(a int64) { CkMinBytes = a }(CkMinBytes)
	CkMinBytes = 0
	cp := edit(t, mkFx, "153", upTo(wentLog))
	cache := t.TempDir()
	_, L := loadV2(cp, Options{CacheDir: cache})
	if L.Checkpoint().Saved != 1 {
		t.Fatalf("not saved: %s", L.Checkpoint().Err)
	}
	orig := edit(t, mkFx, "153", same)
	if !OpenCheckpoint(orig, "", cache).Usable() {
		t.Fatal("the copy's snapshot does not fit the original")
	}
	b, _, L2 := mkBoard(t, orig, Options{CacheDir: cache})
	full, _, _ := mkBoard(t, orig, Options{CacheDir: "off"})
	if !L2.Resumed || L2.ResumeAt == 0 {
		t.Fatalf("not resumed: %s", L2.Checkpoint().Err)
	}
	if b.JSON() != full.JSON() {
		t.Error("resumed board differs from a full read")
	}
	bad := edit(t, mkFx, "153", func(l string) string { return strings.Replace(l, `"wallet":"G27GWaRg`, `"wallet":"H27GWaRg`, 1) })
	if OpenCheckpoint(bad, "", cache).Usable() {
		t.Error("another journal's snapshot taken")
	}
	// prune
	d := t.TempDir()
	for i, n := range []string{"dip_ams_r153", "dip_ams_r131", "dip_ams_r132", "dip_ams_r133", "dip_ams_r134"} {
		f := filepath.Join(d, n+".v3state")
		os.WriteFile(f, nil, 0o644)
		tm := time.Now().Add(time.Duration(i-10) * time.Minute)
		os.Chtimes(f, tm, tm)
	}
	prune(d, filepath.Join(d, "dip_ams_r134.v3state"))
	if _, err := os.Stat(filepath.Join(d, "dip_ams_r153.v3state")); err != nil {
		t.Error("the newest run's snapshot was removed")
	}
	if _, err := os.Stat(filepath.Join(d, "dip_ams_r131.v3state")); err == nil {
		t.Error("the oldest is still there")
	}
}
