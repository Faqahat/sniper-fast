package core

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
)

// dip90 BOUNCER (dipmon-go-90): synthetic records in the engine's own formats (ps90_bn1.rs / ps90_x.rs). LOG: the key, the preload, three
// would-windows (a lag-2 dump by the holder; a dump on the next PKT day; superseded without a dump), skips, a save, the minute status,
// the common paper's row. LIVE: the key, a live window whose tries / fill / exit / close / realized are the T2 machinery's records with
// "kind": "bn1", beside a T2 and a re-arm position whose arm records carry the ledger's notes ("bn1": {..}, "bn1_mult").
const (
	bnKeys     = `"bn1":"log","bn1_hold_pct":6.0,"bn1_first_slots":60,"bn1_bots_min":0,"bn1_preload":"/root/dip/bn1_ledger.json","bn1_state":"/root/dip/bn1_state.json","bn1_ra_mult":null,"bn1_cap":10,"bn1_limit":0.12,"bn1_size":0.25,"bn1_k":null,"bn1_max_windows":4,"bn1_cooldown":2,"bn1_exit_slots":null,"bn1_exit_ms":null,"bn1_botdepth":"off","bn1_rivalgate":"run","bn1_max_fills":100,"bn1_fee_cap":0.3,"bn1_loss_cap":0.3`
	bnKeysLive = `"bn1":"live","bn1_hold_pct":6.0,"bn1_first_slots":60,"bn1_bots_min":0,"bn1_preload":"/root/dip/bn1_ledger.json","bn1_state":"/root/dip/bn1_state.json","bn1_ra_mult":null,"bn1_cap":10,"bn1_limit":0.12,"bn1_size":0.25,"bn1_k":null,"bn1_max_windows":4,"bn1_cooldown":2,"bn1_exit_slots":null,"bn1_exit_ms":null,"bn1_botdepth":"off","bn1_rivalgate":"run","bn1_max_fills":100,"bn1_fee_cap":0.3,"bn1_loss_cap":0.3`
	bnPre      = `"preload":{"ok":true,"path":"/root/dip/bn1_ledger.json","wallets":41250,"events":188400,"good":3120,"slot":484700000,"age_slots":1200,"ovf_wallets":0,"ovf_events":0}`
	bnWould    = `"would":{"age_slots":10,"young_age":true,"create_slot":false,"fresh":{"pct":12.5,"n":3,"thr":20.0,"would_skip":false},"freshwhale":{"wh_dumps":0,"wh_fol":0.0,"would_skip":true},"blocklist":{"would_skip":false},"bundlebait":{"a":{"would_skip":false,"cov":true},"b":{"would_skip":true,"cov":true}}}`
	bnSpeed    = `"speed_us":{"tx_p50":1.4,"tx_p99":9.8,"slot_end_p50":3.1,"slot_end_p99":22.5}`
	mBL        = "MintBN1LAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
)

var d90LogRecs = []string{
	`{"ev":"run_start","t":1797950000000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip90":{"bn1":"log"},"was":{"dip90":{"bn1":"off"}},"path":"/root/dip/ledger_control_r143.json","t":1797950000100000000}`,
	`{"ev":"bn1_preload","name":"BOUNCER","ok":true,"path":"/root/dip/bn1_ledger.json","wallets":41250,"events":188400,"good":3120,"slot":484700000,"age_slots":1200,"ovf_wallets":0,"ovf_events":0,"rule":{"min_events":3},"merged":null,"t":1797950001000000000}`,
	// window 1: a lag-2 dump by the holder, ends "off"
	`{"ev":"bn1_arm","name":"BOUNCER","mode":"log","mint":"MintBN1A","cw":1,"dec_slot":1000,"dec_idx":40,"armed_slot":1001,"en_slot":1011,"holder":{"w":"HoldA","pct":7.25,"led":[5,4],"first":990,"read_slot":1000},"n_hold":12,"bots":2,"cap":10,"limit":0.12,"size":250000000,"k":12,"vsol":41000000000,"vtok":900000000000000,"w":null,"waited_ms":null,` + bnWould + `,"rival_gate":null,"t":1797950010000000000}`,
	`{"ev":"bn1_paper","name":"BOUNCER","mint":"MintBN1A","cw":1,"w":null,"slot":1004,"idx":7,"seller":"HoldA","drop":0.1512,"sold_pct":6.5,"vpre":41000000000,"vpost":35000000000,"seller_is_holder":true,"holder":"HoldA","seller_led":[5,4],"dec_slot":1000,"st1":1003,"st2":1002,"lag2":true,"nth":1,"bots":2,"rival_gate":null,"t":1797950012000000000}`,
	`{"ev":"bn1_window_end","name":"BOUNCER","mode":"log","mint":"MintBN1A","cw":1,"w":null,"why":"off","slot":1005,"dec_slot":1000,"lo":1001,"hi":1004,"states":4,"last_on":1004,"papers":1,"holder":"HoldA","k":12,"size":250000000,"drop":0.12,"cap":10,"t":1797950013000000000}`,
	// not armed: another arm's window on the token (twice, two arms), a position of ours (the state waits)
	`{"ev":"bn1_skip","name":"BOUNCER","mode":"log","mint":"MintBN1B","why":"overlap_armed","detail":"rearm","waits":false,"slot":1100,"holder":"HoldB","pct":6.4,"led":[3,3],"first":1090,"bots":0,"vsol":35000000000,"t":1797950020000000000}`,
	`{"ev":"bn1_skip","name":"BOUNCER","mode":"log","mint":"MintBN1C","why":"overlap_armed","detail":"t2","waits":false,"slot":1101,"holder":"HoldC","pct":9.0,"led":[4,3],"first":1095,"bots":1,"vsol":36000000000,"t":1797950021000000000}`,
	`{"ev":"bn1_skip","name":"BOUNCER","mode":"log","mint":"MintBN1D","why":"blocked_position","detail":"position","waits":true,"slot":1102,"holder":"HoldD","pct":6.1,"led":[3,2],"first":1080,"bots":0,"vsol":33000000000,"t":1797950022000000000}`,
	// window 2 (opened after waiting): a dump by another seller, not lag-2, on the next PKT day; lapsed
	`{"ev":"bn1_arm","name":"BOUNCER","mode":"log","mint":"MintBN1D","cw":2,"dec_slot":1110,"dec_idx":3,"armed_slot":1111,"en_slot":1121,"holder":{"w":"HoldD","pct":6.1,"led":[3,2],"first":1080,"read_slot":1110},"n_hold":8,"bots":0,"cap":10,"limit":0.12,"size":250000000,"k":12,"vsol":33000000000,"vtok":950000000000000,"w":null,"waited_ms":820.5,"would":{"age_slots":30,"young_age":false,"create_slot":false,"freshwhale":{"wh_dumps":2,"wh_fol":3.5,"would_skip":false},"blocklist":{"would_skip":true,"wallet":"HoldD","role":"holder","pct":6.1,"why":"dumper"}},"rival_gate":null,"t":1797950030000000000}`,
	`{"ev":"bn1_paper","name":"BOUNCER","mint":"MintBN1D","cw":2,"w":null,"slot":1113,"idx":2,"seller":"SellX","drop":0.1309,"sold_pct":3.5,"vpre":33000000000,"vpost":29000000000,"seller_is_holder":false,"holder":"HoldD","seller_led":null,"dec_slot":1110,"st1":1112,"st2":null,"lag2":false,"nth":1,"bots":0,"rival_gate":null,"t":1798036431000000000}`,
	`{"ev":"bn1_window_end","name":"BOUNCER","mode":"log","mint":"MintBN1D","cw":2,"w":null,"why":"lapsed","slot":1124,"dec_slot":1110,"lo":1111,"hi":1123,"states":3,"last_on":1113,"papers":1,"holder":"HoldD","k":12,"size":250000000,"drop":0.12,"cap":10,"t":1798036432000000000}`,
	// window 3: a T2 window took the token, no dump
	`{"ev":"bn1_arm","name":"BOUNCER","mode":"log","mint":"MintBN1E","cw":3,"dec_slot":1200,"dec_idx":9,"armed_slot":1201,"en_slot":1211,"holder":{"w":"HoldE","pct":11.0,"led":[7,6],"first":1190,"read_slot":1200},"n_hold":20,"bots":4,"cap":10,"limit":0.12,"size":250000000,"k":12,"vsol":50000000000,"vtok":800000000000000,"w":null,"waited_ms":null,"would":{"age_slots":10,"young_age":true,"create_slot":false},"rival_gate":null,"t":1798036440000000000}`,
	`{"ev":"bn1_window_end","name":"BOUNCER","mode":"log","mint":"MintBN1E","cw":3,"w":null,"why":"superseded","slot":1203,"dec_slot":1200,"lo":1201,"hi":1203,"states":2,"last_on":1202,"papers":0,"holder":"HoldE","k":12,"size":250000000,"drop":0.12,"cap":10,"t":1798036441000000000}`,
	`{"ev":"bn1_save","name":"BOUNCER","ok":true,"path":"/root/dip/bn1_state.json","wallets":41290,"good":3125,"bytes":9100200,"t":1798036450000000000}`,
	`{"ev":"bn1_status","name":"BOUNCER","mode":"log","held":false,"budget":null,` + bnPre + `,"ledger":{"wallets":41290,"events":188950,"good":3125,"pending":14,"newest":484790000,"seen":560,"resolved":546,"bounced":310,"ovf_wallets":0,"ovf_events":0,"dropped_pending":0},` +
		`"core":{"tokens":1830,"txs":904000,"rows":911000,"events":560,"states":7300,"on":41,"cands":7,"windows":3,"open":0,"ends":{"off":1,"lapsed":1,"superseded":1},"papers":2,"papers_lag2":1,"cool":0,"breaks":0},` +
		`"windows":3,"open":0,"waiting":0,"armed_after_waiting":1,"not_armed":{"blocked_position":1,"overlap_armed":2},"ends":{"lapsed":1,"off":1,"superseded":1},` +
		`"paper":{"dumps":2,"lag2":1,"by_holder":1,"days":{"12-22":{"dumps":1,"lag2":1},"12-23":{"dumps":1,"lag2":0}}},` +
		`"live":{"arms":0,"open":0,"not_armed":{},"armed_after_waiting":0,"tries":0,"lands":0,"failed":0,"fee_failed":0,"fills":0,"exits":{},"closed":0,"unsold":0,"realized":0,"realized_n":0,"ends":{}},` +
		`"notes":{"t2":35,"ra":180,"ra_mult":0},"saves":1,"save_errs":0,` + bnSpeed + `,"keys":{` + bnKeys + `},"t":1798036460000000000}`,
	// the common paper's status: the BOUNCER row beside another arm's
	`{"ev":"paper_status","arms":[{"kind":"t2","name":"T2","mode":"live","windows":35,"would_fills":0.0,"fills":4,"paper_fills":3.1,"paper_sol":0.021,"sigma_sol":0.03,"live_sol":0.018,"paired":4,"capped":0,"trust":"ok"},` +
		`{"kind":"bn1","name":"BOUNCER","mode":"log","windows":3,"would_fills":1.25,"fills":0,"paper_fills":0.0,"paper_sol":0.0175,"sigma_sol":0.0125,"live_sol":null,"paired":0,"blocked":null,"saved_sol":null,"capped":0,"trust":"borrowed","landing":"borrowed:*","bar":null,"drift":false,"exit":{"kind":"time-limit","ms":300}}],` +
		`"model":"v2","pairs":4,"queue":0,"records":900,"sha":"e3b351de2cad","t":1798036465000000000,"trades":401564,"windows":38}`,
}

// the T2 and the re-arm position of the live journal (their arm records carry the ledger's notes; the re-arm's its size tier)
func d90Others(notes bool) []string {
	t2n, ran := "", ""
	if notes {
		t2n, ran = `"bn1":{"trig":[4,3]},`, `"bn1":{"h0":[5,4],"seller":null},"bn1_mult":2.0,`
	}
	return []string{
		`{` + t2n + `"ev":"presend_live_arm","w":301,"mint":"` + mT2 + `","trig":{"pct":7.0,"sol":2.0},"t":1798036500000000000}`,
		`{"ev":"presend_attempt","dry":false,"path":"lane-a","sig":"T1","t":1798036500100000000,"w":301}`,
		`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"6042","sig":"T1","t":1798036500200000000,"t_send":1798036500100000000,"w":301}`,
		`{"ev":"presend_live_fill","w":301,"mint":"` + mT2 + `","grpsign":{"would_block_t2":true,"would_block_t2_x":true,"pct":9.0,"pct_x":9.0,"miss":false},"path":"lane-a","sig":"T2","sol_in":350000000,"t":1798036500400000000}`,
		`{"ev":"presend_live_disarm","w":301,"mint":"` + mT2 + `","why":"filled","t":1798036500500000000}`,
		`{"ev":"presend_live_realized","w":301,"mint":"` + mT2 + `","pnl":20000000,"src":"tx"}`,
		`{` + ran + `"ev":"presend_live_arm","w":302,"mint":"` + mRA + `","kind":"rearm","dump":{"pct":8.0,"sol":1.0},"spend":980000000,"t":1798036510000000000}`,
		`{"ev":"presend_attempt","dry":false,"kind":"rearm","path":"lane-a","sig":"R1","t":1798036510100000000,"w":302}`,
		`{"ack":200,"ev":"presend_attempt_land","fee":6000,"kind":"rearm","path":"lane-a","res":"6042","sig":"R1","t":1798036510200000000,"t_send":1798036510100000000,"w":302}`,
		`{"ev":"presend_live_fill","w":302,"mint":"` + mRA + `","kind":"rearm","path":"lane-a","sol_in":980000000,"spend":980000000,"t":1798036510300000000}`,
		`{"ev":"presend_live_disarm","w":302,"mint":"` + mRA + `","kind":"rearm","why":"filled","t":1798036510400000000}`,
		`{"ev":"presend_live_realized","w":302,"mint":"` + mRA + `","kind":"rearm","pnl":-10000000}`,
	}
}

// LIVE: the key, one live window (w 201): three tries (a revert that paid its fee, the fill, one never seen), the fill, the window's
// end, the exit, the sell, the close, the realized result, the rent back; the status and the common paper after it.
var d90LiveOnly = []string{
	`{"ev":"presend_live_ledger_mode","ok":true,"dip90":{"bn1":"live"},"was":{"dip90":{"bn1":"log"}},"path":"/root/dip/ledger_control_r143.json","t":1798036520000000000}`,
	`{"ev":"bn1_skip","name":"BOUNCER","mode":"live","mint":"MintBN1M","why":"max_windows","detail":null,"waits":false,"slot":1990,"holder":"HoldM","pct":6.6,"led":[3,3],"first":1980,"bots":0,"vsol":31000000000,"t":1798036521000000000}`,
	`{"ev":"presend_live_arm","kind":"bn1","w":201,"mint":"` + mBL + `","cw":4,"name":"BOUNCER","holder":{"w":"HoldL","pct":8.1,"led":[6,5],"first":1990,"read_slot":2000},"dec_slot":2000,"dec_idx":3,"n_hold":9,"bots":1,"cap":10,"would":{"age_slots":10,"young_age":true,"create_slot":false},"rival_gate":null,"arm_slot":2001,"en_slot":2011,"k":12,"spend":250000000,"drop":0.12,"lim0":0.00000004,"dry":false,"deferred_ms":35.5,"gates":{"botdepth":"off","rivalgate":"run"}}`,
	`{"ev":"bn1_arm","name":"BOUNCER","mode":"live","mint":"` + mBL + `","cw":4,"dec_slot":2000,"dec_idx":3,"armed_slot":2001,"en_slot":2011,"holder":{"w":"HoldL","pct":8.1,"led":[6,5],"first":1990,"read_slot":2000},"n_hold":9,"bots":1,"cap":10,"limit":0.12,"size":250000000,"k":12,"vsol":40000000000,"vtok":900000000000000,"w":201,"waited_ms":35.5,"would":{"age_slots":10,"young_age":true,"create_slot":false},"rival_gate":null,"t":1798036530000000000}`,
	`{"ev":"presend_attempt","dry":false,"kind":"bn1","mint":"` + mBL + `","n":0,"path":"lane-a","sig":"B1a","slot":2001,"spend":250000000,"t":1798036530100000000,"w":201}`,
	`{"ev":"presend_attempt","dry":false,"kind":"bn1","mint":"` + mBL + `","n":1,"path":"lane-b","sig":"B1b","slot":2001,"spend":250000000,"t":1798036530110000000,"w":201}`,
	`{"ev":"presend_attempt","dry":false,"kind":"bn1","mint":"` + mBL + `","n":2,"path":"lane-a","sig":"B1c","slot":2002,"spend":250000000,"t":1798036530120000000,"w":201}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5110,"kind":"bn1","mint":"` + mBL + `","path":"lane-a","res":"6042","sig":"B1a","t":1798036530200000000,"t_send":1798036530100000000,"w":201}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5110,"kind":"bn1","mint":"` + mBL + `","path":"lane-b","res":"ok","sig":"B1b","t":1798036530300000000,"t_send":1798036530110000000,"w":201}`,
	`{"ack":null,"ev":"presend_attempt_land","fee":0,"kind":"bn1","mint":"` + mBL + `","path":"lane-a","res":"unseen","sig":"B1c","t_send":1798036530120000000,"w":201}`,
	`{"ev":"presend_live_fill","kind":"bn1","w":201,"mint":"` + mBL + `","bn1":{"holder":"HoldL","pct":8.1,"led":[6,5],"dec_slot":2000,"cw":4,"arm_slot":2001,"name":"BOUNCER"},"grpsign":{"would_block_t2":true,"would_block_t2_x":true,"pct":9.0,"pct_x":9.0,"miss":false},"client":"JitoLabs","fee":5110,"path":"lane-b","sig":"B1b","sol_in":250000000,"spend":250000000,"tip":0,"t":1798036530300000000}`,
	`{"ev":"presend_live_disarm","kind":"bn1","w":201,"mint":"` + mBL + `","bn1":{"cw":4,"arm_slot":2001,"en_slot":2011,"sent":3,"why":"filled"},"why":"filled","t":1798036530400000000}`,
	`{"ev":"bn1_window_end","name":"BOUNCER","mode":"live","mint":"` + mBL + `","cw":4,"w":201,"why":"filled","slot":2002,"dec_slot":2000,"lo":2001,"hi":2002,"states":2,"last_on":2001,"papers":1,"holder":"HoldL","k":12,"size":250000000,"drop":0.12,"cap":10,"t":1798036530410000000}`,
	`{"ev":"bn1_paper","name":"BOUNCER","mint":"` + mBL + `","cw":4,"w":201,"slot":2002,"idx":4,"seller":"HoldL","drop":0.14,"sold_pct":8.1,"vpre":40000000000,"vpost":34000000000,"seller_is_holder":true,"holder":"HoldL","seller_led":[6,5],"dec_slot":2000,"st1":2001,"st2":2000,"lag2":true,"nth":1,"bots":1,"rival_gate":null,"t":1798036530420000000}`,
	`{"ev":"presend_live_exit","kind":"bn1","w":201,"mint":"` + mBL + `","why":"timer","slots_held":2,"value":262000000,"t":1798036531000000000}`,
	`{"ev":"presend_live_sell_land","kind":"bn1","w":201,"mint":"` + mBL + `","fee":5000,"sig":"S1","slot":2004,"sol":262000000,"t":1798036531100000000}`,
	`{"ev":"presend_live_close","kind":"bn1","w":201,"mint":"` + mBL + `","result":"sold","exit_why":"timer","spend":250000000,"held_s":0.9,"curve_pnl":12000000,"buy_sigs":["B1b"],"sell_sigs":[["S1",1]],"client":"JitoLabs","path":"lane-b"}`,
	`{"ev":"presend_live_realized","kind":"bn1","w":201,"mint":"` + mBL + `","bn1":{"holder":"HoldL","pct":8.1,"led":[6,5],"dec_slot":2000,"cw":4,"name":"BOUNCER"},"pnl":11500000,"src":"tx"}`,
	`{"ev":"presend_live_ata_close","mint":"` + mBL + `","ok":true,"delta":2039280}`,
	`{"ev":"bn1_status","name":"BOUNCER","mode":"live","held":false,"budget":null,` + bnPre + `,"ledger":{"wallets":41300,"events":189000,"good":3126,"pending":9,"newest":484791000,"seen":575,"resolved":566,"bounced":322,"ovf_wallets":0,"ovf_events":0,"dropped_pending":0},` +
		`"core":{"tokens":1835,"txs":905500,"rows":912600,"events":575,"states":7340,"on":44,"cands":9,"windows":4,"open":0,"ends":{"off":1,"lapsed":1,"superseded":1,"filled":1},"papers":3,"papers_lag2":2,"cool":1,"breaks":0},` +
		`"windows":4,"open":0,"waiting":0,"armed_after_waiting":2,"not_armed":{"blocked_position":1,"max_windows":1,"overlap_armed":2},"ends":{"filled":1,"lapsed":1,"off":1,"superseded":1},` +
		`"paper":{"dumps":3,"lag2":2,"by_holder":2,"days":{"12-22":{"dumps":1,"lag2":1},"12-23":{"dumps":2,"lag2":1}}},` +
		`"live":{"arms":1,"open":0,"not_armed":{"max_windows":1},"armed_after_waiting":1,"tries":3,"lands":2,"failed":1,"fee_failed":5110,"fills":1,"exits":{"timer":1},"closed":1,"unsold":0,"realized":11500000,"realized_n":1,"ends":{"filled":1}},` +
		`"notes":{"t2":36,"ra":181,"ra_mult":1},"saves":1,"save_errs":0,` + bnSpeed + `,"keys":{` + bnKeysLive + `},"t":1798036540000000000}`,
	`{"ev":"paper_status","arms":[{"kind":"bn1","name":"BOUNCER","mode":"live","windows":4,"would_fills":1.25,"fills":1,"paper_fills":0.75,"paper_sol":0.0276,"sigma_sol":0.015,"live_sol":0.0115,"paired":1,"blocked":null,"saved_sol":null,"capped":0,"trust":"wait","landing":"borrowed:*","bar":null,"drift":false,"exit":{"kind":"time-limit","ms":300}}],"model":"v2","t":1798036545000000000}`,
}

func d90LiveRecs(notes bool) []string {
	return append(append(append([]string{}, d90LogRecs...), d90Others(notes)...), d90LiveOnly...)
}

func d90Text(t *testing.T, recs []string, key string) (string, *D43Section, *D52Report, *View) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, key)
	if sec == nil {
		t.Fatalf("no %s section", key)
	}
	return strings.Join(sec.Lines, "\n"), sec, R, v
}

func d90Row(v *View, kind string) *ArmKindAgg {
	rows, _ := v.KindRows()
	for i := range rows {
		if rows[i].Kind == kind {
			return &rows[i]
		}
	}
	return nil
}

// LOG: the block's numbers are the last status's; the paper arm's expected fills and PAPER P&L; no kind row (nothing was sent)
func TestD90BouncerLog(t *testing.T) {
	txt, sec, R, v := d90Text(t, d90LogRecs, "d90bn1")
	if !strings.HasPrefix(sec.Title, "BOUNCER (BN1; dip90 dump-ledger arm") {
		t.Errorf("title %q", sec.Title)
	}
	for _, w := range []string{
		"BOUNCER LOG · ledger: wallets 41,290, events 188,950, GOOD wallets 3,125, pending 14 · preload OK: wallets 41,250, events 188,400, good 3,120, slot 484,700,000",
		"  windows opened 3 (open 0, waiting 0, armed after waiting 1) · tokens 1,830, dumps seen 560, states 7,300 (ON 41), candidates 7",
		"  NOT ARMED 3: overlap_armed 2 (rearm 1 t2 1), blocked_position 1 (position 1) · skip records whose state keeps waiting 1",
		"  window ends 3: lapsed 1, off 1, superseded 1 · ended windows with a dump >= the limit: 2 of 3 (67%)",
		"  RA's / T2's arm rules on the 3 windows (log only, none sits in front): would skip blocklist 1 bundlebait.b 1 freshwhale 1 young_age 2",
		"  PAPER dumps >= the limit inside windows 2 (lag-2 1, by the holder 1) · by PKT day: 12-22 dumps 1 lag-2 1 | 12-23 dumps 1 lag-2 0",
		"  PAPER ARM (the common paper, LOG, trust borrowed): windows 3 · EXPECTED FILLS 1.2 · PAPER P&L +0.0175 ◎ ±0.0125 = +0.0140 ◎ per expected fill",
		"  LIVE: no live window (would-windows and paper only, nothing sent) · budgets when live: fills 0 / 100 · failed-try fees 0.000000 / 0.3 ◎ · realized +0.0000 ◎ vs loss cap 0.3 ◎",
		"  keys (bn1_...): botdepth off, bots_min 0, cap 10, cooldown 2, fee_cap 0.3, first_slots 60, hold_pct 6.0, limit 0.12, loss_cap 0.3, max_fills 100, max_windows 4, preload /root/dip/bn1_ledger.json, rivalgate run, size 0.25, state /root/dip/bn1_state.json",
		"  added work p50 / p99: 1.4 / 9.8 us per tx, 3.1 / 22.5 us per slot end · ledger saves 1 (errors 0) · the ledger's notes on T2 arms 35, re-arm arms 180, RA size tier used 0",
		"  source: the last bn1_status of 1 (",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "status, more") || strings.Contains(txt, "engine start") || len(sec.Tones) != 0 {
		t.Errorf("no extra status field, one engine start, no warning:\n%s\n%v", txt, sec.Tones)
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"name": "BOUNCER"`, `"kind": "bn1"`, `"mode": "log"`, `"held": false`, `"budget": null`, `"source": "status"`, `"windows": 3`, `"open": 0`, `"waiting": 0`,
		`"armed_after_waiting": 1`, "\"not_armed\": {\n  \"overlap_armed\": 2,\n  \"blocked_position\": 1\n }", `"good": 3125`, `"expected_fills": 1.25`, `"paper_sol": 0.0175`,
		`"bn1_hold_pct": 6.0`, `"bn1_max_fills": 100`, `"bn1_k": null`, `"tx_p99": 9.8`, "\"fills\": {\n   \"used\": 0,\n   \"limit\": 100\n  }", `"cap_sol": 0.3`, `"by_holder": 1`,
		"\"12-23\": {\n    \"dumps\": 1,\n    \"lag2\": 0\n   }", `"ended_with_dump": 2`, `"engine_starts": 1`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	// CONTROL STATE: the key under the arm's name; nothing sent: no BOUNCER kind row, T2 untouched
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `BOUNCER (key "bn1"): LOG`) || !strings.Contains(ctl, "off -> log") {
		t.Errorf("CONTROL:\n%s", ctl)
	}
	if d90Row(v, "bn1") != nil || len(v.Kinds) != 0 {
		t.Errorf("a kind row without a live record: %+v", v.Kinds)
	}
	if d52Sec(R, "d90sr1") != nil {
		t.Errorf("a SEER block without an sr1 record")
	}
}

// LIVE: a live fill -> realized. The block's live numbers and budgets; the BOUNCER row of the per-arm split holds it and only it; the
// T2 and re-arm rows hold theirs; the rows add up to the run's total.
func TestD90BouncerLive(t *testing.T) {
	recs := d90LiveRecs(true)
	txt, sec, R, v := d90Text(t, recs, "d90bn1")
	for _, w := range []string{
		"BOUNCER LIVE · ledger: wallets 41,300, events 189,000, GOOD wallets 3,126, pending 9",
		"  windows opened 4 (open 0, waiting 0, armed after waiting 2)",
		"  NOT ARMED 4: overlap_armed 2 (rearm 1 t2 1), blocked_position 1 (position 1), max_windows 1",
		"  window ends 4: filled 1, lapsed 1, off 1, superseded 1 · ended windows with a dump >= the limit: 3 of 4 (75%)",
		"  PAPER dumps >= the limit inside windows 3 (lag-2 2, by the holder 2)",
		"  PAPER ARM (the common paper, LIVE, trust wait): windows 4 · EXPECTED FILLS 2.0 (would-windows 1.2 + the live windows' paper 0.8) · PAPER P&L +0.0276 ◎ ±0.0150 = +0.0138 ◎ per expected fill · its live side: fills 1, +0.0115 ◎ (paired 1)",
		"  LIVE: arms 1 (open 0, armed after waiting 1; not armed max_windows 1) · tries 3, landed 2, failed 1 · fills 1, closed 1 (unsold 0) · failed-try fees 0.000005 ◎ · REALIZED +0.0115 ◎ (1) · exits timer 1 · live window ends filled 1",
		"  budgets: fills 1 / 100 · failed-try fees 0.000005 / 0.3 ◎ · realized +0.0115 ◎ vs loss cap 0.3 ◎",
		"  the file's \"kind\": \"bn1\" records (whole file, to the newest record): arms 1 · tries 3, landings 6042 1 ok 1 unseen 1 · fills 1 (spend 0.2500 ◎), closed 1 · failed-try fees 0.000005 ◎ (1) · realized +0.0115 ◎ (1, 1 W)",
		"  source: the last bn1_status of 2 (",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "live"`, `"windows": 4`, `"fee_failed": 5110`, `"realized": 11500000`, `"realized_n": 1`, "\"fills\": {\n   \"used\": 1,\n   \"limit\": 100\n  }",
		"\"fee\": {\n   \"used\": 5110,\n   \"cap_sol\": 0.3\n  }", "\"loss\": {\n   \"realized\": 11500000,\n   \"cap_sol\": 0.3\n  }", `"expected_fills": 2.0`, `"live_sol": 0.0115`,
		`"windows_live": 1`, `"in_live_windows": 1`, `"spend": 250000000`, `"wins": 1`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	// THE PER-ARM SPLIT: BOUNCER its own row (never T2's, never the re-arm's), the rows add up to the run's pre-send total
	const (
		t2Net = 20000000 - 5000
		raNet = -10000000 - 6000
		bnNet = 11500000 + 2039280 - 5110
	)
	bn, t2, ra := d90Row(v, "bn1"), d90Row(v, "t2"), d90Row(v, "rearm")
	if bn == nil || bn.Name != "BOUNCER" || bn.Fills != 1 || bn.Wins != 1 || bn.NReal != 1 || bn.Real != 11500000 || bn.Rent != 2039280 || bn.Fees != 5110 || bn.FeeN != 1 || bn.Sent != 3 ||
		bn.Arms != 1 || bn.Net != bnNet {
		t.Fatalf("the BOUNCER row %+v", bn)
	}
	if t2 == nil || t2.Fills != 1 || t2.Real != 20000000 || t2.Fees != 5000 || t2.Sent != 1 || t2.Net != t2Net {
		t.Fatalf("the T2 row %+v", t2)
	}
	if ra == nil || ra.Fills != 1 || ra.Real != -10000000 || ra.Fees != 6000 || ra.Sent != 1 || ra.Net != raNet {
		t.Fatalf("the re-arm row %+v", ra)
	}
	_, tot := v.KindRows()
	if tot.Net != t2Net+raNet+bnNet || v.Total != tot.Net || v.PS.Net != tot.Net || tot.Fills != 3 {
		t.Fatalf("the rows' sum: total %+v, run total %d", tot, v.Total)
	}
	if v.T2.Fills != 1 || v.T2.Net != t2Net || v.RA.Fills != 1 || v.RA.Net != raNet || v.RA.Sent != 1 || v.RA.Arms != 1 {
		t.Fatalf("T2 %+v / RA %+v hold a BOUNCER figure", v.T2, v.RA)
	}
	if k := v.Kinds[0]; k.Kind != "bn1" || k.Res.Get("6042") != 1 || k.Res.Get("ok") != 1 || k.Res.Get("unseen") != 1 || k.Ends.Get("filled") != 1 {
		t.Fatalf("the BOUNCER kind's landings / ends %+v", k)
	}
	// its window records never count as T2's (arms, ends)
	if v.PS.Disarms.Get("filled") != 1 {
		t.Fatalf("T2's window ends hold BOUNCER's: %d", v.PS.Disarms.Get("filled"))
	}
	// the trade: BN1 in the trades tables, BOUNCER as the arm's name; its own lane in the older T2 / RA tables
	tags := map[string]string{}
	var bt *Trade
	for _, tr := range v.Trades {
		tags[tr.Mint] = KindTag(tr)
		if tr.Mint == mBL {
			bt = tr
		}
	}
	if tags[mBL] != "BN1" || tags[mT2] != "T2" || tags[mRA] != "RA" {
		t.Fatalf("tags %v", tags)
	}
	if bt == nil || bt.Rearm || bt.PSKind != "bn1" || TradeKind(bt) != "bn1" || KindName(bt.PSKind) != "BOUNCER" || !bt.HasPnl || bt.Pnl != 11500000 || bt.Res != "sold" ||
		bt.Spend.Int() != 250000000 {
		t.Fatalf("the BOUNCER trade %+v", bt)
	}
	if laneKind("bn1") != "BN1" || laneKind("sr1") != "SR1" || laneKind("rearm") != "RA" || laneKind("mc1") != "T2" || d63Arm("bn1") != "bn1" || d63Arm("sr1") != "sr1" || d63Arm("rearm") != "rearm" || d63Arm("mc1") != "t2" {
		t.Errorf("laneKind / d63Arm")
	}
	if f := M90Fill(v, 201, mBL); f != "BN1" {
		t.Errorf("the fill's lane in the v5 table: %q", f)
	}
	// a T2-only LOG rule (group at signing) flags the T2 fill, never the BOUNCER fill that carries the same verdict
	F := v.Filt
	if it, ok := F.Flag(301, mT2); !ok || !it.Has("grpsign") {
		t.Errorf("GRPSIGN does not flag the T2 fill: %+v (ok %v)", it, ok)
	}
	if it, ok := F.Flag(201, mBL); ok && it.Has("grpsign") {
		t.Errorf("GRPSIGN (a T2 rule) flags the BOUNCER fill: %+v", it)
	}
	// the snapshot: the arm's P&L line, the block, the trade's tag; CONTROL STATE
	_, ctx := d52View(d52Model(t, recs))
	snap := SnapshotText(v, ctx, 110)
	for _, w := range []string{"BOUNCER   +0.0135 SOL", "dip52     BOUNCER (BN1; dip90 dump-ledger arm", "BOUNCER live: tries sent 3", "BN1 " + mBL[:8]} {
		if !strings.Contains(snap, w) {
			t.Errorf("snapshot lacks %q", w)
		}
	}
	sj := SnapshotJSON(v, ctx, nil)
	for _, w := range []string{`"d90bn1": {`, `"kind": "bn1"`, `"name": "BOUNCER"`, `"bn1_live": {`} {
		if !strings.Contains(sj, w) {
			t.Errorf("snapshot JSON lacks %s", w)
		}
	}
	if strings.Contains(sj, `"d90sr1"`) {
		t.Errorf("a SEER block in the JSON")
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `BOUNCER (key "bn1"): LIVE`) || !strings.Contains(ctl, "log -> live") {
		t.Errorf("CONTROL:\n%s", ctl)
	}
}

// M90Fill: the lane of a fill in the v5 fills table ("" = not there).
func M90Fill(v *View, w int64, mint string) string {
	if v.V5 == nil {
		return ""
	}
	if f := v.V5.Fill(w, mint); f != nil {
		return f.Kind
	}
	return ""
}

// BOUNCER's realized result counts in the RUN P&L as every arm's: with it minus without it = its pnl
func TestD90InRunNet(t *testing.T) {
	recs := d90LiveRecs(true)
	v, _ := d52View(d52Model(t, recs))
	var without []string
	for _, r := range recs {
		if !(strings.Contains(r, `"presend_live_realized"`) && strings.Contains(r, `"kind":"bn1"`)) {
			without = append(without, r)
		}
	}
	v2, _ := d52View(d52Model(t, without))
	if v.Total-v2.Total != 11500000 {
		t.Errorf("RUN P&L with BOUNCER's realized %d, without %d: the difference must be its +0.0115 SOL", v.Total, v2.Total)
	}
}

// The ledger's notes on the other arms' records ("bn1": {..} on a T2 / re-arm arm, "bn1_mult" on a re-arm arm) change nothing: the
// snapshot (text and JSON) of a journal with them = without them; alone they make no block.
func TestD90NotesIgnored(t *testing.T) {
	a := append([]string{`{"ev":"run_start","t":1797950000000000000}`}, d90Others(true)...)
	b := append([]string{`{"ev":"run_start","t":1797950000000000000}`}, d90Others(false)...)
	Ma, Mb := d52Model(t, a), d52Model(t, b)
	va, ca := d52View(Ma)
	vb, cb := d52View(Mb)
	if ja, jb := SnapshotJSON(va, ca, nil), SnapshotJSON(vb, cb, nil); ja != jb {
		t.Errorf("the notes change the JSON:\n%s", firstDiffLine(jb, ja))
	} else if strings.Contains(ja, "d90") || strings.Contains(ja, "BOUNCER") {
		t.Errorf("a BOUNCER part without a bn1 record")
	}
	if ta, tb := SnapshotText(va, ca, 110), SnapshotText(vb, cb, 110); ta != tb {
		t.Errorf("the notes change the text:\n%s", firstDiffLine(tb, ta))
	}
	if Ma.D52.d90 != nil {
		t.Errorf("the notes made a state-arm accumulator")
	}
}

// No bn1 / sr1 record: no block, no accumulator, nothing named after the arms in the snapshot (the older blocks' journals).
func TestD90Absent(t *testing.T) {
	for i, recs := range [][]string{d52Recs, d62lRecs, d65Recs, d68mc1Recs, d81Recs, d82Recs, d87mc3Recs, d89Recs} {
		M := d52Model(t, recs)
		v, ctx := d52View(M)
		R := M.D52.Report(v, M)
		if d52Sec(R, "d90bn1") != nil || d52Sec(R, "d90sr1") != nil || M.D52.d90 != nil {
			t.Fatalf("journal %d: a state-arm block without a record of it", i)
		}
		js, txt := SnapshotJSON(v, ctx, nil), SnapshotText(v, ctx, 110)
		for _, w := range []string{"d90", "BOUNCER", "SEER", "BN1", "SR1"} {
			if strings.Contains(js, w) || strings.Contains(txt, w) {
				t.Errorf("journal %d: %q in the snapshot", i, w)
			}
		}
	}
	// a common-paper row of the kind alone (the arm off: no record of its own) makes no block
	M := d52Model(t, append(append([]string{}, d52Recs...), d90LogRecs[len(d90LogRecs)-1]))
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d90bn1") != nil {
		t.Errorf("a block from the common paper's row alone")
	}
}

// the hold, a budget hit, a failed preload, run_end's part over the last status, the records without a status, a second engine start
func TestD90HeldBudgetPreloadEnd(t *testing.T) {
	// "live" at the first read: HELD at log
	held := []string{d90LogRecs[0],
		`{"ev":"presend_live_ledger_mode","ok":false,"dip90":true,"key":"bn1","err":"held","kept":"log","path":"/x/ctl.json","t":1797950000050000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip90":{"bn1":"log","bn1_limit":0.1},"was":{"dip90":{"bn1":"off","bn1_limit":0.12}},"path":"/x/ctl.json","t":1797950000100000000}`,
		`{"ev":"bn1_status","name":"BOUNCER","mode":"log","held":true,"budget":null,"preload":null,"ledger":null,"core":null,"windows":0,"open":0,"waiting":0,"armed_after_waiting":0,"not_armed":{},"ends":{},"paper":{"dumps":0,"lag2":0,"by_holder":0,"days":{}},"live":{"arms":0,"open":0,"not_armed":{},"armed_after_waiting":0,"tries":0,"lands":0,"failed":0,"fee_failed":0,"fills":0,"exits":{},"closed":0,"unsold":0,"realized":0,"realized_n":0,"ends":{}},"notes":{"t2":0,"ra":0,"ra_mult":0},"saves":0,"save_errs":0,"speed_us":{"tx_p50":0.0,"tx_p99":0.0,"slot_end_p50":0.0,"slot_end_p99":0.0},"keys":{"bn1":"log","bn1_limit":0.1,"bn1_max_fills":100,"bn1_fee_cap":0.3,"bn1_loss_cap":0.3},"t":1797950060000000000}`}
	txt, sec, R, _ := d90Text(t, held, "d90bn1")
	if !strings.HasPrefix(txt, "BOUNCER LOG (live HELD at log: write \"log\", then \"live\") · LEDGER loading: nothing runs yet · preload not read yet") || sec.Tones[0] != "warn" {
		t.Errorf("held:\n%s", txt)
	}
	if !strings.Contains(txt, "  REFUSED key values 1 (the old value stays; last 7:33:20 PM PKT bn1: held)") || sec.Tones[1] != "" {
		t.Errorf("the hold's refusal:\n%s", txt)
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`BOUNCER (key "bn1"): LOG`, "REFUSED (held), stays log", `BOUNCER limit (price drop) (key "bn1_limit"): 0.1`, "0.12 -> 0.1"} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
	// a bad value of a key: refused, the block says which and why (a warning)
	bad := append(append([]string{}, held...), `{"ev":"presend_live_ledger_mode","ok":false,"dip90":true,"key":"bn1_limit","err":"\"bn1_limit\": 0.9 (a number 0.03..0.5)","path":"/x/ctl.json","t":1797950065000000000}`)
	txt, sec, _, _ = d90Text(t, bad, "d90bn1")
	if !strings.Contains(txt, "  REFUSED key values 2 (the old value stays; last 7:34:25 PM PKT bn1_limit: \"bn1_limit\": 0.9 (a number 0.03..0.5))") || sec.Tones[1] != "warn" ||
		!strings.Contains(JSONDumps(sec.JSON), `"refused": 2`) {
		t.Errorf("a refused value:\n%s", txt)
	}
	// another arm's refusal is not this arm's
	if M := d52Model(t, append(append([]string{}, d81Recs...), d90LogRecs[1:]...)); M.D52.d90["bn1"].refused != 0 {
		t.Errorf("LC1's refusals counted as BOUNCER's")
	}
	// a path key is printed as written
	pk := append(append([]string{}, held...), `{"ev":"presend_live_ledger_mode","ok":true,"dip90":{"bn1_preload":"/root/dip/Bn1_Ledger_B.json"},"was":{"dip90":{"bn1_preload":"/root/dip/bn1_ledger.json"}},"path":"/x/ctl.json","t":1797950070000000000}`)
	_, _, R, _ = d90Text(t, pk, "d90bn1")
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, `BOUNCER ledger preload (key "bn1_preload"): /root/dip/Bn1_Ledger_B.json`) {
		t.Errorf("the path key:\n%s", ctl)
	}
	// a failed preload: an empty ledger, a warning
	fail := append(append([]string{}, d90LogRecs[:2]...), `{"ev":"bn1_preload","name":"BOUNCER","ok":false,"path":"/root/dip/bn1_ledger.json","err":"/root/dip/bn1_ledger.json: No such file or directory (os error 2)","in_use":false,"wallets":0,"events":0,"merged":null,"t":1797950001000000000}`)
	txt, sec, _, _ = d90Text(t, fail, "d90bn1")
	if !strings.Contains(txt, "BOUNCER LOG · no status record yet · preload FAILED (/root/dip/bn1_ledger.json: No such file or directory (os error 2)): an EMPTY ledger") || sec.Tones[0] != "warn" ||
		!strings.Contains(txt, "source: no bn1_status record yet: counted from the arm's records") {
		t.Errorf("preload failed:\n%s", txt)
	}
	// the key alone: the block says so
	txt, _, _, _ = d90Text(t, d90LogRecs[:2], "d90bn1")
	if !strings.HasPrefix(txt, "BOUNCER LOG · no status record yet · preload not read yet") || !strings.Contains(txt, "windows opened 0 (open ?, waiting ?, armed after waiting 0)") {
		t.Errorf("key only:\n%s", txt)
	}
	// no status yet: the windows, skips, ends, dumps counted from the records
	txt, sec, _, _ = d90Text(t, d90LogRecs[:len(d90LogRecs)-2], "d90bn1")
	for _, w := range []string{"windows opened 3 (open ?, waiting ?, armed after waiting 1)", "NOT ARMED 3: overlap_armed 2 (rearm 1 t2 1), blocked_position 1 (position 1)",
		"window ends 3: lapsed 1, off 1, superseded 1", "PAPER dumps >= the limit inside windows 2 (lag-2 1, by the holder 1) · by PKT day: 12-22 dumps 1 lag-2 1 | 12-23 dumps 1 lag-2 0",
		"PAPER ARM: the common paper has no row of kind \"bn1\" yet", "budgets when live: fills 0 / 100 · failed-try fees 0.000000 / 0.3 ◎"} {
		if !strings.Contains(txt, w) {
			t.Errorf("records only lacks %q:\n%s", w, txt)
		}
	}
	if js := JSONDumps(sec.JSON); !strings.Contains(js, `"source": "records"`) || !strings.Contains(js, `"status_t": null`) || !strings.Contains(js, `"open": null`) {
		t.Errorf("records only JSON:\n%s", js)
	}
	// a budget hit: back to LOG, held there; the loss shows against its cap
	live := d90LiveRecs(false)
	bud := append(append([]string{}, live[:len(live)-2]...),
		`{"ev":"bn1_budget","name":"BOUNCER","why":"bn1_loss_cap","what":"realized -0.3100 SOL <= -0.3000","fills":7,"t":1798036550000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip90":{"bn1":"log"},"was":{"dip90":{"bn1":"live"}},"budget":"bn1_loss_cap","t":1798036550000000001}`,
		strings.NewReplacer(`"mode":"live","held":false,"budget":null`, `"mode":"log","held":false,"budget":"bn1_loss_cap"`, `"realized":11500000,"realized_n":1`, `"realized":-310000000,"realized_n":7`,
			`"fills":1,"exits"`, `"fills":7,"exits"`, `"t":1798036540000000000`, `"t":1798036560000000000`).Replace(live[len(live)-2]))
	txt, sec, R, _ = d90Text(t, bud, "d90bn1")
	if !strings.HasPrefix(txt, "BOUNCER LOG BUDGET bn1_loss_cap (realized -0.3100 SOL <= -0.3000): back to LOG · ledger") || sec.Tones[0] != "warn" ||
		!strings.Contains(txt, "budgets: fills 7 / 100 · failed-try fees 0.000005 / 0.3 ◎ · realized -0.3100 ◎ vs loss cap 0.3 ◎") {
		t.Errorf("budget:\n%s", txt)
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, `BOUNCER (key "bn1"): LOG`) || !strings.Contains(ctl, "live -> log") {
		t.Errorf("CONTROL after the budget:\n%s", ctl)
	}
	// before the next minute status: the budget record says it (the last status still says live)
	txt, sec, _, _ = d90Text(t, bud[:len(bud)-1], "d90bn1")
	if !strings.HasPrefix(txt, "BOUNCER LOG BUDGET bn1_loss_cap (realized -0.3100 SOL <= -0.3000): back to LOG · ledger") || sec.Tones[0] != "warn" {
		t.Errorf("budget before the next status:\n%s", txt)
	}
	// run_end's part over the last status: its counts, every window ended
	end := append(append([]string{}, live...),
		`{"ev":"run_end","presend_live":{"dip90_bouncer":{"name":"BOUNCER","mode":"live","held":false,"budget":null,"keys":{`+bnKeysLive+`},"ledger":{"wallets":41310,"events":189100,"good":3127,"seen":580,"resolved":570,"bounced":325},`+
			`"core":{"tokens":1836,"txs":906000,"events":580,"states":7350,"on":45,"windows":5,"papers":3,"breaks":0},"windows":5,"not_armed":{"blocked_position":1,"max_windows":1,"overlap_armed":2},`+
			`"ends":{"filled":1,"lapsed":1,"off":1,"stopped":1,"superseded":1},"paper":{"dumps":3,"lag2":2,"by_holder":2},`+
			`"live":{"arms":1,"open":0,"not_armed":{"max_windows":1},"armed_after_waiting":1,"tries":3,"lands":2,"failed":1,"fee_failed":5110,"fills":1,"exits":{"timer":1},"closed":1,"unsold":0,"realized":11500000,"realized_n":1,"ends":{"filled":1}},`+
			`"notes":{"t2":36,"ra":181,"ra_mult":1},"saves":2,"save_errs":0,"ctl_changes":2,"ctl_errors":0,"speed_us":{"tx_p50":1.4,"tx_p99":9.9,"slot_end_p50":3.1,"slot_end_p99":22.6}}}}`)
	txt, sec, _, _ = d90Text(t, end, "d90bn1")
	for _, w := range []string{"ledger: wallets 41,310, events 189,100, GOOD wallets 3,127, pending 9", "windows opened 5 (open 0, waiting 0, armed after waiting 2)",
		"window ends 5: filled 1, lapsed 1, off 1, stopped 1, superseded 1", "ledger saves 2 (errors 0)", "source: run_end's part (the engine's last word) over the last bn1_status of 2",
		"engine's run_end dip90_bouncer: core.breaks 0", "keys.bn1_hold_pct 6.0", "by PKT day: 12-22 dumps 1 lag-2 1 | 12-23 dumps 2 lag-2 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("run_end lacks %q:\n%s", w, txt)
		}
	}
	if js := JSONDumps(sec.JSON); !strings.Contains(js, `"source": "run_end"`) || !strings.Contains(js, `"windows": 5`) || !strings.Contains(js, `"tx_p99": 9.9`) {
		t.Errorf("run_end JSON:\n%s", js)
	}
	// a second engine start in the file: the status counts the last start, the block says so
	again := append(append([]string{}, d90LogRecs...), `{"ev":"run_start","t":1798036600000000000}`, strings.Replace(d90LogRecs[len(d90LogRecs)-2], `"windows":3,"open":0,"waiting":0`, `"windows":0,"open":0,"waiting":0`, 1))
	txt, sec, _, _ = d90Text(t, again, "d90bn1")
	if !strings.Contains(txt, "windows opened 0 (open 0") || !strings.Contains(txt, "the file has records of the arm from 2 engine starts: the status counts the last start only") ||
		!strings.Contains(JSONDumps(sec.JSON), "\"records\": {\n  \"own\": {\n   \"arm\": 3,") {
		t.Errorf("two engine starts:\n%s\n%s", txt, JSONDumps(sec.JSON))
	}
}

// SEER (sr1): the same shape through the table: its own block, names, tag and kind row; its status's own fields (model / threshold)
// on the "status, more" line as they come; BOUNCER beside it keeps its own numbers.
func TestD90Seer(t *testing.T) {
	sr := func(s string) string {
		return strings.NewReplacer("bn1", "sr1", "BOUNCER", "SEER", "MintBN1", "MintSR1X").Replace(s)
	}
	var recs []string
	recs = append(recs, d90LiveRecs(false)...)
	for _, r := range d90LogRecs[1:] {
		if strings.Contains(r, `"paper_status"`) {
			continue
		}
		r = sr(r)
		if strings.Contains(r, `"ev":"sr1_status"`) {
			r = strings.Replace(r, `"name":"SEER",`, `"name":"SEER","model":{"sha256":"ab12cd34","trees":120},"thr":0.0007987704455935,`, 1)
		}
		recs = append(recs, r)
	}
	for _, r := range d90LiveOnly[2:] {
		if strings.Contains(r, `"ev":"presend_`) && strings.Contains(r, `"kind":"bn1"`) || strings.Contains(r, `presend_live_ata_close`) {
			recs = append(recs, strings.Replace(sr(r), `"w":201`, `"w":401`, 1))
		}
	}
	txt, sec, R, v := d90Text(t, recs, "d90sr1")
	if !strings.HasPrefix(sec.Title, "SEER (SR1; dip90 model arm") {
		t.Errorf("title %q", sec.Title)
	}
	for _, w := range []string{"SEER LOG · ledger: wallets 41,290", "windows opened 3 (open 0, waiting 0, armed after waiting 1)", "  status, more: model.sha256 ab12cd34, model.trees 120, thr 0.0007987704455935",
		"the file's \"kind\": \"sr1\" records (whole file, to the newest record): arms 1 · tries 3, landings 6042 1 ok 1 unseen 1 · fills 1", "source: the last sr1_status of 1 ("} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if js := JSONDumps(sec.JSON); !strings.Contains(js, `"name": "SEER"`) || !strings.Contains(js, "\"status_more\": {\n  \"model\": {\n   \"sha256\": \"ab12cd34\",\n   \"trees\": 120\n  },\n  \"thr\": 0.0007987704455935\n }") {
		t.Errorf("JSON:\n%s", js)
	}
	// each arm its own row and block
	bn, se := d90Row(v, "bn1"), d90Row(v, "sr1")
	if bn == nil || se == nil || bn.Name != "BOUNCER" || se.Name != "SEER" || bn.Fills != 1 || se.Fills != 1 || bn.Real != 11500000 || se.Real != 11500000 || bn.Sent != 3 || se.Sent != 3 {
		t.Fatalf("rows %+v %+v", bn, se)
	}
	btxt := strings.Join(d52Sec(R, "d90bn1").Lines, "\n")
	if !strings.Contains(btxt, "BOUNCER LIVE") || !strings.Contains(btxt, "windows opened 4") || strings.Contains(btxt, "status, more") {
		t.Errorf("BOUNCER beside SEER:\n%s", btxt)
	}
	for _, tr := range v.Trades {
		if strings.HasPrefix(tr.Mint, "MintSR1X") && (KindTag(tr) != "SR1" || KindName(tr.PSKind) != "SEER") {
			t.Errorf("the SEER trade's tag %q", KindTag(tr))
		}
	}
	if ctl := strings.Join(d52Sec(R, "control").Lines, "\n"); !strings.Contains(ctl, `SEER (key "sr1"): LOG`) || !strings.Contains(ctl, `BOUNCER (key "bn1"): LIVE`) {
		t.Errorf("CONTROL:\n%s", ctl)
	}
}

// SEND PROFILES (the landing / bill / realized per send arm): a state arm's fill is its own row, never T2's and never the re-arm's
func TestD90SendRows(t *testing.T) {
	recs := []string{`{"ev":"run_start","t":1797950000000000000}`,
		`{"ev":"presend_live_fill","w":1,"mint":"` + mT2 + `","sol_in":350000000,"tx_behind":4,"trig":{"slot":10},"t":1797950001000000000}`,
		`{"ev":"presend_live_realized","w":1,"mint":"` + mT2 + `","pnl":1000000}`,
		`{"ev":"presend_live_fill","w":2,"kind":"rearm","mint":"` + mRA + `","sol_in":490000000,"spend":490000000,"tx_behind":9,"trig":{"slot":20},"t":1797950002000000000}`,
		`{"ev":"presend_live_realized","w":2,"kind":"rearm","mint":"` + mRA + `","pnl":2000000}`,
		`{"ev":"presend_live_fill","w":3,"kind":"bn1","mint":"` + mBL + `","sol_in":250000000,"spend":250000000,"tx_behind":2,"trig":{"slot":30},"t":1797950003000000000}`,
		`{"ev":"presend_live_realized","w":3,"kind":"bn1","mint":"` + mBL + `","pnl":4000000}`}
	M := d52Model(t, recs)
	v, _ := d52View(M)
	sec := d52Sec(M.D52.Report(v, M), "send63")
	if sec == nil {
		t.Fatalf("no send63 section")
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{"\"t2/base\": {\n   \"fills\": 1,", "\"rearm/base\": {\n   \"fills\": 1,", "\"bn1/base\": {\n   \"fills\": 1,", `"realized_lamports": 4000000`, `"realized_lamports": 2000000`,
		`"realized_lamports": 1000000`} {
		if !strings.Contains(js, w) {
			t.Errorf("send rows lack %s:\n%s", w, js)
		}
	}
}

// every synthetic record is one JSON object; with D90_SYNTH_DIR set the journals are also written there (the binary's sample rows:
// synthetic90_log.jsonl, synthetic90_live.jsonl)
func TestD90SyntheticJournals(t *testing.T) {
	sets := map[string][]string{"synthetic90_log.jsonl": d90LogRecs, "synthetic90_live.jsonl": d90LiveRecs(true)}
	for name, recs := range sets {
		for i, r := range recs {
			var o map[string]any
			if err := json.Unmarshal([]byte(r), &o); err != nil || o["ev"] == nil {
				t.Errorf("%s record %d: %v: %s", name, i, err, r)
			}
		}
		if dir := os.Getenv("D90_SYNTH_DIR"); dir != "" {
			if err := os.WriteFile(filepath.Join(dir, name), []byte(strings.Join(recs, "\n")+"\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
}

// THE SAME SNAPSHOT AS dipmon-go-89 ON JOURNALS WITHOUT A STATE ARM: the sha256 of the snapshot JSON and text of every older test's
// synthetic journal, printed by the dip89 source (commit f91e722c: the same model / view helpers, fixed clock and price; 30 runs, one
// value each). A change of any of them is a change of an old journal's output.
var d90Pins = []struct {
	name       string
	recs       []string
	json, text string
}{
	{"d43", d43Recs, "0fe0ed2ca3fb2a22edaef44163d2c31dd3a33d864e7dc50d724e057e27c1e2a0", "e9e0a04607c26a2640c8a98482613d8fd7c34793b4ea82420edc1e7a30ffca04"},
	{"d52", d52Recs, "d3fa92246cb1ad926283b6a3af8b40ccb3c64995d9bdc05ac655a46672162e45", "309bb9ce90ad598e09ba5fecf9715f5a3759af4d01b69ddf02bad070a93f252e"},
	{"d62l", d62lRecs, "624d860b563f1d949431d30a52cb8fbaf0c7b2c40a0d8bf2ad011b2b6a7230e3", "18f06c22f872e53755256f57ed827357b5e84dde1332df8438847a377f3c0258"},
	{"d62q", d62qRecs, "7db81115bcd6b7ed83225dd52c73845bb5c51c842a8888cb88fd8792c3b8a25d", "c2b6b04b57513d44ddb1a27ab19defe37dbe77c8c4db3032be389a956a90d577"},
	{"d63send", d63SendRecs, "78aceadc6ab04061151845a3748e7b2a9fe04b493fd3ad0392b3bc54643fd15f", "baf309d48e986fc528a114793b3764f2d1451f6aa5f49d4269da0a8867d81787"},
	{"d65", d65Recs, "a9df3fcf19533bf2171425072d2c50bbee942d12721fb4fc3991b7bbbbd58491", "f27b9b76d57cebdeec9b7ef8a2b0cd983fc12dc84183077e1762190d4c642d57"},
	{"d67", d67Recs, "fc1e2e38dac9c647246149ffd6d5255026c948d9a9004101197d76786a07c725", "0b28d8d37bb9ab413bd7209839d02022c8b76f5ea7741a9ece774e42ad17d3ef"},
	{"d68", d68Recs, "bfc5016cb6ac4ddeb84f4a2e92862d82c93065892b5bc0ecd2e502f818e7260c", "a9907263dfc40c5f34ed8f9679bee99829d4be50ff94709edc28f78e5f79e61d"},
	{"d68cx", d68cxRecs, "794a834f60c63c81bfea727126d15556fc55ef06b3a782987a905148751c50f9", "35d5ac97ac4d059816c696f476a4d1a103ede2a54420b9c6c8574bc7ab8af0f0"},
	{"d68mc1", d68mc1Recs, "343fa593debe77173daa755b673463292782cab9bd2a1481612c8284919e8f6c", "81db91d87a74611da20aa83b536973bf2d7a563f928279e6e45efb6d734a45e4"},
	{"d69", d69Recs, "cfcdce6ad77e9b146685613a76362d6235a09c746e1145900f8e766ea19946c0", "2bf17d4ac20782df777414a89712b44ad5cdd74a7d485fc4079efb551063f987"},
	{"d78mc2", d78mc2Recs, "186f968de4286098ed9695fdb2719cea1791a5776c4d3ff505c322dd7c9a5691", "f87de1934c7618160f1816e0e5dbfe8e4490744e34b4b372b4cc91826811ffd2"},
	{"d79", d79Recs, "459430ba2a2c5959a2e2e7ba35eb99be36ac27dafa2e1927bea5c70dc23b3d71", "6e19e50b827dcf1e3d9f3308a13cd3b3cb3488586247b5dadc506b2379ff5f00"},
	{"d80", d80Recs, "7b5493e4e368bb70a9ce3bf9405495907783982c4d3481cce6a46340c7551953", "349765696670e0f4ec597ebda0f9b273323f0233e78a9ab176a972e6c24677de"},
	{"d81", d81Recs, "421b5c8ce2590b14ed25f957adc29bc3e929fac3e145fb786bc1ca559bc38999", "3df371427e86954877b170671d60dab61032d43abe2ffae89cc35d97927f8b17"},
	{"d82", d82Recs, "3966dc70431f13773cd34da926833829c02bf5a843355ab96f367e8adc948c2f", "021509aa4f6ddc983eaf696a32358d1ded697184d3466fae08dde1627276d21d"},
	{"d87mc3", d87mc3Recs, "1ad9b87fad26a594a763761f3ab1ddeebe0a02b47f0acbab8d88d370f290c9e0", "a0d10d7dfcddecbb5e429624616b71ccbd69bbe12344a009f0a4f4bc1ae77673"},
	{"d89", d89Recs, "e14dca0c40cb223f97a78efd27c42bb403ff24bf3ec93b3eae299206843b8205", "33c6c60e2387f1651f845924035bd905bf91dcbef70379d890c9c8dce336338d"},
	{"v5", v5Recs, "23830af540f563e13e32da1dbe96d782de133dba100381cb7eb6cc94a4ae619d", "417e9cea9ef91bd860e7dab37eee90c168c5a13cb58862519dc95959b3fd0e7a"},
}

func TestD90OldJournalsAs89(t *testing.T) {
	for _, p := range d90Pins {
		M := NewModel(0, 100)
		var ls [][]byte
		for _, r := range p.recs {
			ls = append(ls, []byte(r))
		}
		M.FeedJSONL(ls)
		v, ctx := d52View(M)
		js, tx := SnapshotJSON(v, ctx, nil), SnapshotText(v, ctx, 110)
		if got := fmt.Sprintf("%x", sha256.Sum256([]byte(js))); got != p.json {
			t.Errorf("%s: the snapshot JSON is not dipmon-go-89's (sha256 %s, 89's %s)", p.name, got, p.json)
		}
		if got := fmt.Sprintf("%x", sha256.Sum256([]byte(tx))); got != p.text {
			t.Errorf("%s: the snapshot text is not dipmon-go-89's (sha256 %s, 89's %s)", p.name, got, p.text)
		}
		if M.D52.d90 != nil {
			t.Errorf("%s: a state-arm accumulator without a record of one", p.name)
		}
	}
}

// dip90 part 3: THE GATE TAP block: the newest gate_tap_status (run_end's "dip90_gate" over it); no record = no section
func TestD90GateBlock(t *testing.T) {
	st := func(noop, wh int, stale string) string {
		return `{"ev":"gate_tap_status","gate_tap":"on","ra_gate":"log","ra_gate_min":1,"ra_gate_slots":20,"ra_gate_big":10,"on_s":600,"slot":484700000,"newest":484699998,"idle_s":1,"stale":` + stale +
			`,"book":{"noop":` + strconv.Itoa(noop) + `,"fail":2100,"tokens":310,"tokens_held":300,"wallets":41,"wallets_cap":4096,"own":3,"no_tok":12000,"multi":7,"late":2,"sat":0,"tok_ovf":0,"wal_ovf":0,"sig_ovf":0,"pend_ovf":0,"slots":1500,"slots_again":0},` +
			`"feed":{"seen":250000,"sent":16000,"dropped":0,"queue":0,"taken":16000,"dup":120,"drain_cut":0},"tok_slots":5200,"tok_slots_ge3":1900,"att":{"t2":480,"ra":96,"busy":0},` +
			`"ra":{"judged":96,"would_withhold":` + strconv.Itoa(wh) + `,"big":40,"stale":0},"arms":{"t2":30,"ra":8},"fills":{"t2":3,"ra":2,"ra_would_withhold":1,"ra_big":1},` +
			`"ra_realized":{"none":[1,-0.0123],"some":[0,0.0],"big":[1,0.0456]},"speed_us":{"drain_p50":0.2,"drain_p99":1.5},"ctl":{"changes":1,"errors":0},"t":1797957803331262022}`
	}
	recs := []string{`{"ev":"run_start","t":1797957800000000000}`, st(9000, 20, "false"), st(13900, 31, "false")}
	txt, sec, _, _ := d90Text(t, recs, "d90gate")
	for _, w := range []string{
		"GATE TAP ON · ra_gate log (min 1 tries in 20 slots; big >= 10)",
		"  tries counted: do-nothing 13,900, failed 2,100 · tokens with tries 310, signers 41 · token-slots with tries 5,200 (>= 3 tries 1,900)",
		"  feed: txs looked at 250,000, gate tries 16,000, DROPPED on a full queue 0, taken 16,000 (same tx again 120)",
		"  RE-ARM tries judged 96: WOULD WITHHOLD 31, big 40, stale (open) 0 · records annotated: tries T2 480 RA 96 (copy busy 0), arms T2 30 RA 8",
		"  fills: T2 3, RA 2 (the filling try would have been withheld 1, big 1) · RA realized by gate tries in the 20 slots before the landing: none 1 (",
		"source: the last gate_tap_status of 2 status records",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("tones %v", sec.Tones)
	}
	if v, ok := sec.JSON.Get("ra"); !ok || v == nil {
		t.Errorf("no ra in the JSON")
	}
	// a stale tap warns; run_end's part is the last word
	recs = append(recs, st(14000, 33, "true"), `{"ev":"run_end","presend_live":{"dip90_gate":{"gate_tap":"on","ra_gate":"log","ra_gate_min":1,"ra_gate_slots":20,"ra_gate_big":10,"idle_s":75,"stale":true,"book":{"noop":14100,"fail":2100},"ra":{"judged":99,"would_withhold":35,"big":41,"stale":3}}},"t":1797957900000000000}`)
	txt, sec, _, _ = d90Text(t, recs, "d90gate")
	if !strings.Contains(txt, "STALE: no gate try counted for 75 s") || sec.Tones[0] != "warn" || !strings.Contains(txt, "RE-ARM tries judged 99: WOULD WITHHOLD 35") {
		t.Errorf("run_end / stale:\n%s (tones %v)", txt, sec.Tones)
	}
	// no gate record: no section
	M := d52Model(t, []string{`{"ev":"run_start","t":1797957800000000000}`})
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d90gate") != nil {
		t.Errorf("a section without a record")
	}
}
