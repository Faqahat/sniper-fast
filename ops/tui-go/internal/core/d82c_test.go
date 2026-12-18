package core

import (
	"strings"
	"testing"
)

// dip82c (dipmon-go-74c): LC1's OWN wallet. The engine's lc1_state carries "wallet" only with --lc1-wallet: the LC1 block gets one
// wallet line (address, balance, spent since the run's first read, the minimum, NOT in the run wallet's kill switch) and the JSON a
// "wallet" object; without it the block is dipmon-go-74b's (TestD81Golden / TestD82Golden unchanged).
func TestD82cWalletLine(t *testing.T) {
	w := `"wallet":{"address":"AohekTkFsU8YFtevDB4ixsHekjpJEFvBsHHzm7hxrCZN","kind":"keystore","src":"/root/prod/lc1_wallet.enc","bal":0.29,"start_bal":0.3,"spent":0.01,"min_sol":0.05,"ready":true,"not_ready":null,"reads":4,"conflicts":0,"kill_switch":"run wallet only"}`
	recs := append(append([]string{}, d81Recs[:len(d81Recs)-1]...),
		`{"armed":0,"arms":1,"budgets_left":{"catch_fee":0.84,"catch_hours":5.9,"fail_fee":2.6,"fills":59,"hours":12.0,"loss":1.0},"creates":2,"ev":"lc1_state","mode":"log","t":1797500008000000000,`+w+`}`)
	txt, sec, _, _ := d81Text(t, recs)
	if !strings.Contains(txt, "LC1 wallet AohekTkF… balance 0.2900 SOL, spent 0.0100 SOL") || !strings.Contains(txt, "NOT in the run wallet's kill switch") || strings.Contains(txt, "NOT READY") {
		t.Errorf("no wallet line:\n%s", txt)
	}
	js := JSONDumps(sec.JSON)
	if !strings.Contains(js, `"wallet": {`) || !strings.Contains(js, `"kill_switch": "run wallet only"`) {
		t.Errorf("JSON wallet:\n%s", js)
	}
	// not ready: said
	nr := strings.Replace(strings.Replace(w, `"ready":true`, `"ready":false`, 1), `"not_ready":null`, `"not_ready":"the LC1 wallet holds 0.0400 SOL < lc1_wallet_min_sol 0.0500"`, 1)
	recs[len(recs)-1] = strings.Replace(recs[len(recs)-1], w, nr, 1)
	txt, _, _, _ = d81Text(t, recs)
	if !strings.Contains(txt, "NOT READY: the LC1 wallet holds 0.0400 SOL") {
		t.Errorf("not ready unsaid:\n%s", txt)
	}
	// without "wallet": no line, no JSON key
	txt, sec, _, _ = d81Text(t, d81Recs)
	if strings.Contains(txt, "LC1 wallet") || strings.Contains(JSONDumps(sec.JSON), `"wallet"`) {
		t.Errorf("a wallet line without --lc1-wallet:\n%s", txt)
	}
}
