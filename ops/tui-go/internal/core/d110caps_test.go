package core

import (
	"strconv"
	"strings"
	"testing"
)

// dip110 (27 Dec): SELLER's own caps may be switched off ("off" in the status' limits, and in the control key): no limit is shown, no cap is ever said to be
// reached because of it; a cap that is still a number is judged as before
func TestD110SellerCapsOff(t *testing.T) {
	recs := d100Recs(t)
	at := func(sec int64) string { return strconv.FormatInt(1798300000000000000+sec*1000000000, 10) }
	ctl := func(sec int64, was, now, more string) string {
		return `{"ev":"presend_live_ledger_mode","ok":true,"dip100":{"sl1":"` + now + `"` + more + `},"was":{"dip100":{"sl1":"` + was + `"}},"path":"/x/ctl.json","t":` + at(sec) + `}`
	}
	st := func(sec int64, limits, more string) string {
		return `{"ev":"sl1_live_status","on":true,"held":false,"why":null,"budget":null,"limits":{"size":490000000,` + limits + `},"dry":false,"picks":40,"slots":33,"skips":{},"sales_seen":6,"yields":2,"built_dry":0,"sent":240,"not_sent":{},` +
			`"arm":{"arms":7,"fills":72,"closed":72,"open":0,"failed":130,"realized":-1510000000,"realized_n":72,"unsold":0,"ends":{},"exits":{}},"caps":{"fills":72,"fees":410000000,"realized":-1510000000,"orphan":0,"open":0,"starts":1` + more + `},"t":` + at(sec) + `}`
	}
	a := append(append([]string{}, recs...), ctl(1, "off", "log", ""), ctl(130, "log", "live", ""))
	see := func(what string, more []string, want, not []string) *D43Section {
		t.Helper()
		txt, sec, _, _ := d90Text(t, append(append([]string{}, a...), more...), "d100seller")
		for _, w := range want {
			if !strings.Contains(txt+sec.Title, w) {
				t.Errorf("%s: misses %q\n%s", what, w, txt)
			}
		}
		for _, w := range append(not, "922337") {
			if strings.Contains(txt+sec.Title, w) {
				t.Errorf("%s: says %q\n%s", what, w, txt)
			}
		}
		return sec
	}
	lim := func(sec *D43Section, k string) any {
		m, _ := sec.JSON.Get("live_money")
		if m == nil {
			return nil
		}
		l, _ := m.(*JObj).Get("limits")
		v, _ := l.(*JObj).Get(k)
		return v
	}
	// all off: the counts, no limit, no warning
	sec := see("all off", []string{st(190, `"fills":"off","fees":"off","loss":"off"`, "")}, []string{"LIVE · both models", "fills 72 (no cap) · failed-try fees 0.4100 (no cap) · realized -1.5100 ◎, lost 1.5100 (no cap; one buy: 0.4900)",
		"none of its own caps: only the run's limits stop it (kill switch, profit lock, breaker, fee budget)"}, []string{"A CAP IS REACHED", "at most"})
	if len(sec.Tones) != 0 {
		t.Errorf("no cap, and it warns: %v", sec.Tones)
	}
	if lim(sec, "fills") != "off" || lim(sec, "fees") != "off" || lim(sec, "loss") != "off" {
		t.Errorf("json: %v %v %v", lim(sec, "fills"), lim(sec, "fees"), lim(sec, "loss"))
	}
	// one still a number: judged as before
	see("the fills alone off", []string{st(190, `"fills":"off","fees":500000000,"loss":2100000000`, "")}, []string{"fills 72 (no cap) · failed-try fees 0.4100 of 0.5000", "lost 1.5100 of 2.1000 (one buy: 0.4900)"}, []string{"A CAP IS REACHED", "none of its own caps"})
	see("the fee cap is reached", []string{st(190, `"fills":"off","fees":300000000,"loss":"off"`, "")}, []string{"failed-try fees 0.4100 of 0.3000", "lost 1.5100 (no cap; one buy: 0.4900)", "A CAP IS REACHED"}, []string{"none of its own caps"})
	see("the loss cap is reached", []string{st(190, `"fills":"off","fees":"off","loss":1000000000`, "")}, []string{"lost 1.5100 of 1.0000 (one buy: 0.4900)", "A CAP IS REACHED"}, nil)
	see("the fills cap is reached", []string{st(190, `"fills":60,"fees":"off","loss":"off"`, "")}, []string{"fills 72 of at most 60", "A CAP IS REACHED"}, nil)
	// the peak rule beside a loss cap that is off: what was given back is still said
	see("peak, the loss cap off", []string{st(190, `"fills":"off","fees":"off","loss":"off","loss_from":"peak"`, `,"best":200000000`)}, []string{"lost 1.7100 (no cap; one buy: 0.4900)", "counted from the best point +0.2000"}, []string{"A CAP IS REACHED"})
	// before the first status: the control file's words
	caps := `{"ev":"sl1_caps","path":"/x","start":2,"fills":72,"fees":410000000,"realized":-1510000000,"orphan":0,"t":` + at(130) + `}`
	see("from the control file", []string{ctl(131, "live", "live", `,"sl1_max_fills":"off","sl1_fee_cap":"off","sl1_loss_cap":"off"`), caps}, []string{"fills 72 (no cap) · failed-try fees 0.4100 (no cap)"}, []string{"A CAP IS REACHED"})
	see("from the control file, numbers", []string{ctl(131, "live", "live", `,"sl1_max_fills":60,"sl1_fee_cap":0.3,"sl1_loss_cap":1.0`), caps}, []string{"fills 72 of at most 60 · failed-try fees 0.4100 of 0.3000", "A CAP IS REACHED"}, []string{"no cap"})
}

// dip110 "blocklist_send_ra": RE-ARM's own mode of the per-order blocklist: said once it is set, beside the run's; without it no line of it
func TestD110BlocklistRa(t *testing.T) {
	st := func(more string) []string {
		return []string{`{"changed":{},"ev":"presend_live_filter_state","fh":"abc","fv":2,"src":"control","state":{"blocklist_send":"log"` + more + `,"whale":"live"},"t":1797100000100000000}`}
	}
	sec := func(recs []string, key string) string {
		t.Helper()
		M := d52Model(t, recs)
		v, _ := d52View(M)
		s := d52Sec(M.D52.Report(v, M), key)
		if key == "fstate" {
			s = v5Sec(M.V5.Report(1797100000200000000, nil, nil), "fstate")
		}
		if s == nil {
			t.Fatalf("no section %s", key)
		}
		return strings.Join(s.Lines, "\n")
	}
	with, without := st(`,"blocklist_send_ra":"live"`), st("")
	if x := sec(with, "fstate"); !strings.Contains(x, "blocklist_send log · blocklist_send_ra live") {
		t.Errorf("filter state: %s", x)
	}
	if x := sec(with, "control"); !strings.Contains(x, `RA per-order blocklist (key "blocklist_send_ra"): LIVE`) {
		t.Errorf("modes: %s", x)
	}
	for _, k := range []string{"fstate", "control"} {
		if x := sec(without, k); strings.Contains(x, "blocklist_send_ra") {
			t.Errorf("%s names it without the key: %s", k, x)
		}
	}
}
