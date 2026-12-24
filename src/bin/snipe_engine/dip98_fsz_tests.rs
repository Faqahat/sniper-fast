// =====================================================================================================================
// dip98 engine tests: SIZE BY FLAGS and E1's log (ps98_fsz.rs; the pure core's own tests: src/flagsize.rs)
//  * the keys: ranges, refusals, misspelled keys, E1 "live"; the first-read hold; "sr1" off; what each change says
//  * THE GOLDEN: absent, off, log and a held live = dip92's digest once this part's own records / lines / fields are cut
//  * THE FLAGS a try gets, slot by slot, from SEER's decisions and the rivals' tries as a run has them; a stale list, a silent stream, a held
//    model, an ended or unknown window: today's size
//  * THE MONEY PATH: two sizes in one window, one fill, its cost, its records, its result; the loss cap, the fill cap; the balance; "rec_size_mult"
//  * E1's log and the other size against src/flagsize.rs' replay of the same fill; no sale changed
//  * THE SENDER THREAD (dry): log and equal sizes = the same transactions; a bigger try = the transaction composed without the sender
//  * the added sender time (measured)
//  * (ignored) a day of the tape: the flags against HOLDON's table (logs/scripts/e2e98.sh)
// =====================================================================================================================
use super::*;
use super::super::dip65_tests::{cut_key, golden_ra_lines, ra_digest, CTL_R124ISH, DIP63_GOLDEN_RA};
use super::super::ps93_both::dip93_both_tests as t93;
use super::super::ps94_sp1::dip94_sp1_tests as t94;
use t93::Ctx;

const USER: Pk = [0x5Au8; 32];
const S: u64 = 1_000_000_000;
const G: Pk = [0xA1u8; 32];
const X: Pk = [0xE1u8; 32];
const BAD: Pk = [0xBDu8; 32];
const RE_ON: [&str; 4] = ["--presend-live-rearm", "on", "--presend-live-rearm-size-sol", "0.3"];
const CAP: u64 = 1_000_000_000;
fn parse(j: &str) -> std::result::Result<Ctl, String> { ctl_parse(j.as_bytes(), CAP) }
fn keys(c: &mut Ctx, j: &str) { let j = format!("{{{j}}}"); c.tap(|p| p.fs98_apply(parse(&j), "t")); }
fn rkeys(c: &mut Ctx, j: &str) { let j = format!("{{{j}}}"); c.tap(|p| p.rec91_apply(super::super::ps91_rec::ctl_parse(j.as_bytes()), "t")); }
/// SEER + BOTH at log on a model that is dated now, a list, the part at log
fn up(tag: &str, extra: &[&str]) -> Ctx { let mut c = Ctx::new(tag, extra); c.on(""); c.fresh(); c }
fn live(c: &mut Ctx, more: &str) { keys(c, r#""flag_size": "log""#); keys(c, &format!(r#""flag_size": "live"{}{more}"#, if more.is_empty() { "" } else { ", " })); assert_eq!(c.p.bh90.fs98.eff.0, M3::Live); }
/// ONE DUE TRY of window `w` at `slot` as the sender works it without a thread: the RECORD rules' spend, the flags, the registration
fn due(c: &mut Ctx, w: u64, slot: u64, room: bool) -> ([u8; 64], Option<T98>) {
    c.seq += 1;
    let (n, sh) = (c.seq as u32, c.p.sh.clone());
    let sw = sh.wins.lock().unwrap().iter().find(|s| s.id == w).cloned().expect("the sender's window");
    let base = if sh.f47.rec.on.load(Ordering::Relaxed) { super::super::ps91_rec::judge(&sh, &sw, slot, arbx::fast::mono_ns()).map_or(sw.spend, |j| j.spend) } else { sw.spend };
    let t = sh.f47.fs98.judge(w, n, slot, sw.rearm, base, |_| room);
    if let Some(t) = &t { sh.f47.fs98.tx.send(*t).unwrap(); }
    let mut sg = [0u8; 64]; sg[..8].copy_from_slice(&c.seq.to_be_bytes()); sg[8] = 0x98; sg[9] = 0xA7;
    c.atx.send(Att { sp: None, w, n, mint: sw.mint, sig: sg, tag: pl::PS_TAG | (0xD98A << 32) | c.seq, path: "helius-ps".into(), client: "JitoLabs".into(), slot, deadline: slot + 1,
        lim: 1.0, min_out: 1, p_sign: 1.0, sign_pos: (slot, 0, 0), t_send: slot * 1_000_000, roles: pl::Roles { guard: Some(2), ata: Some(3), buy: Some(5), tip: Some(6) },
        tip: 200_000, wst: "written", ob6: 0.0, grd: pslive::Grd::default(), fa: None, bd: None, x46: psprobe46::X46 { spend: t.map_or(base, |t| t.used), ..Default::default() }, rf: None, rg: None, rv7: None }).unwrap();
    c.p.drain_atts();
    c.drain();
    (sg, t)
}
fn cls(c: &Ctx, w: u64, s: u64) -> Option<&'static str> { c.p.sh.f47.fs98.get(w, s).map(|f| f.cls.s()) }
fn wait(c: &mut Ctx, done: impl Fn(&Ctx) -> bool, what: &str) { for _ in 0..500 { c.p.fs98_tick(); c.drain(); if done(c) { return; } std::thread::sleep(Duration::from_millis(2)); } panic!("{what}"); }
/// a RE-ARM window on token `k` (dump in slot `s0` + 2, armed at `s0` + 5), with the filler token; both listed rivals try it in `s0` + 3, SEER says
/// `score` of the dump's slot
fn ra(c: &mut Ctx, k: u8, z: &mut t93::Tk, s0: u64, score: Option<f64>, rivals: bool) -> (t93::Tk, u64) {
    let mut t = c.token(k, s0, &[(BAD, 7.0), (G, 8.0)]);
    let d = t.sell_tok(BAD, t93::pct(7.0));
    c.tx(s0 + 2, 5, vec![d], vec![]);
    c.clock(z, s0 + 3, s0 + 3);
    if rivals { c.both(&t.mint, s0 + 3); }
    c.clock(z, s0 + 4, s0 + 4);
    if let Some(x) = score { c.say(&t.mint, s0 + 3, x); }
    c.clock(z, s0 + 5, s0 + 5);
    let w = *c.p.armed.get(&t.mint).unwrap_or_else(|| panic!("no window: {:?}", c.recs.iter().rev().take(6).collect::<Vec<_>>()));
    (t, w)
}

#[test]
fn dip98_ctl_parse_and_defaults() {
    let d = Keys::default();
    assert_eq!((d.mode, d.one, d.both, d.max, d.arms, d.loss, d.fills, d.one_log, d.e1), (M3::Off, None, 750_000_000, 800_000_000, 3, 300_000_000, 100, 750_000_000, M3::Off));
    assert_eq!((d.e1_n, d.e1_b, d.e1_a, d.e1_h, d.e1_s), (4, 0.5, 0.6, 5.0, 0.2));
    let c = parse("{}").unwrap();
    assert!(!c.any && c.errs.is_empty() && c.vals.len() == KEYS.len() && c.vals.iter().all(|v| v.1 == Kv::Absent));
    let c = parse(r#"{"flag_size": "live", "flag_size_one": 0.6, "flag_size_both": 0.8, "flag_size_max": 0.9, "flag_size_arms": ["RA"], "flag_size_loss_cap": 0.2, "flag_size_max_fills": 40, "flag_size_one_log": 0.7,
        "e1_exit": "log", "e1_min_buyers": 5, "e1_before": 0.4, "e1_after": 0.7, "e1_hold_slots": 6, "e1_stop": 0.25}"#).unwrap();
    assert!(c.any && c.errs.is_empty() && c.vals.iter().all(|v| matches!(v.1, Kv::Val(_))), "every key takes a valid value: {:?}", c.errs);
    let err = |j: &str| { let c = parse(j).unwrap(); assert!(c.any); c.errs.iter().map(|e| e.0.clone()).collect::<Vec<_>>() };
    for (j, k) in [(r#"{"flag_size": "on"}"#, "flag_size"), (r#"{"flag_size": true}"#, "flag_size"), (r#"{"e1_exit": "live"}"#, "e1_exit"), (r#"{"flag_size_both": 1.2, "flag_size_max": 0.9}"#, "flag_size_both"), (r#"{"flag_size_max": 1.01}"#, "flag_size_max"),
        (r#"{"flag_size_one": 0.85}"#, "flag_size_one"), (r#"{"flag_size_one": 0}"#, "flag_size_one"), (r#"{"flag_size_arms": ["T2", "LR1"]}"#, "flag_size_arms"), (r#"{"flag_size_arms": []}"#, "flag_size_arms"), (r#"{"flag_size_arms": "T2"}"#, "flag_size_arms"),
        (r#"{"flag_size_loss_cap": 0}"#, "flag_size_loss_cap"), (r#"{"flag_size_max_fills": 0}"#, "flag_size_max_fills"), (r#"{"flag_size_max_fills": 2.5}"#, "flag_size_max_fills"), (r#"{"e1_min_buyers": 0}"#, "e1_min_buyers"), (r#"{"e1_hold_slots": 1}"#, "e1_hold_slots"),
        (r#"{"flag_sise": "live"}"#, "flag_sise"), (r#"{"flag_size_two": 1}"#, "flag_size_two"), (r#"{"flagsize": "log"}"#, "flagsize"), (r#"{"e1_exits": "log"}"#, "e1_exits")] { assert_eq!(err(j), vec![k], "{j}"); }
    assert!(parse(r#"{"e1_exit": "live"}"#).unwrap().errs[0].1.contains("LOG ONLY"));
    // the run's per-buy cap
    assert_eq!(ctl_parse(br#"{"flag_size_both": 0.75}"#, 600_000_000).unwrap().errs.len(), 1);
    assert!(ctl_parse(b"[1]", CAP).is_err() && ctl_parse(b"{", CAP).is_err());
}

/// a live at the first read is held; "sr1" off: no flags, said aloud; a refused key keeps the old value; every change prints a line
#[test]
fn dip98_hold_changes_and_no_model() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = Ctx::new("d98hold", &RE_ON);
    let n0 = c.recs.len();
    keys(&mut c, ""); assert!(!c.p.bh90.fs98.used && c.recs.len() == n0);
    let mut c = Ctx::new("d98hold", &RE_ON);
    keys(&mut c, r#""flag_size": "live""#);
    let mode = |c: &Ctx| (c.p.bh90.fs98.eff.0, c.p.sh.f47.fs98.mode.load(Ordering::Relaxed), c.p.bh90.fs98.held);
    assert_eq!(mode(&c), (M3::Log, 1, true));
    assert!(c.lines.iter().any(|l| l.contains("is HELD (live at the first read)")) && c.lines.iter().any(|l| l.contains("FLAG SIZE LOG: every try at today's size, its flags written down [live HELD]")), "{:?}", c.lines);
    // "sr1" off: said aloud, no window gets a flag
    assert!(c.lines.iter().any(|l| l.contains("*** FLAG SIZE: NO FLAGS: \"sr1\" is off")), "{:?}", c.lines);
    assert_eq!((c.ev("flag_size_state").len(), c.last_state()), (1, "sr1_off".to_string()));
    keys(&mut c, r#""flag_size": "live", "flag_size_both": 0.6"#); assert_eq!(mode(&c), (M3::Log, 1, true), "still held");
    keys(&mut c, r#""flag_size": "log""#); assert_eq!(mode(&c), (M3::Log, 1, false));
    keys(&mut c, r#""flag_size": "live""#); assert_eq!(mode(&c), (M3::Live, 2, false));
    assert!(c.lines.iter().any(|l| l.contains("*** FLAG SIZE LIVE: [\"T2\",\"RA\"] tries signed in a slot with BOTH flags spend 0.750 SOL, with one flag today's size; at most 0.800 SOL a buy ***")), "{:?}", c.lines);
    // a refused value keeps the old one
    let e = c.p.bh90.fs98.ctl_errors;
    keys(&mut c, r#""flag_size": "live", "flag_size_both": 3.0"#);
    assert_eq!((c.p.bh90.fs98.k.both, c.p.bh90.fs98.ctl_errors, mode(&c).0), (750_000_000, e + 1, M3::Live));
    keys(&mut c, r#""flag_size": "nonsense""#); assert_eq!(mode(&c).0, M3::Live, "a refused mode keeps the old one");
    keys(&mut c, ""); assert_eq!((mode(&c), c.p.sh.f47.fs98.on()), ((M3::Off, 0, false), false));
    // the part runs with the model: fresh = known; held back = no flags
    let mut c = up("d98hold2", &RE_ON);
    keys(&mut c, r#""flag_size": "log""#);
    assert_eq!(c.last_state(), "ok");
    c.p.sr1.b.hold = Some("model_old"); c.p.fs98_tick(); c.drain();
    assert_eq!((c.last_state(), c.p.sh.f47.fs98.state.load(Ordering::Relaxed)), ("model_old".to_string(), 5));
    c.p.sr1.b.hold = None; c.p.fs98_tick(); c.drain();
    assert_eq!(c.last_state(), "ok");
    // "flag_size" alone runs BOTH's part (its keys absent) once "sr1" is on
    let mut c = Ctx::new("d98hold3", &RE_ON);
    keys(&mut c, r#""flag_size": "log""#);
    c.keys(r#""sr1": "log""#);
    c.ticks(|p| p.sr1.core.is_some(), "SEER's core did not come up");
    assert!(c.p.sr1.b.core.is_some(), "BOTH runs for the flags");
}
/// EACH RECORD ONLY WITH ITS OWN KEY, also for a fill that cannot be replayed (its sale never shows)
#[test]
fn dip98_each_record_only_with_its_key() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = up("d98only", &RE_ON);
    let mut z = c.token(90, 1000, &[]);
    for (i, (k, both, alt, e1)) in [(r#""flag_size": "log""#, true, 1usize, 0usize), (r#""flag_size": "log""#, false, 2, 0), (r#""flag_size": "log", "e1_exit": "log""#, true, 3, 1), (r#""e1_exit": "log""#, true, 3, 2), (r#""flag_size": "log", "flag_size_both": 0.3"#, true, 3, 2)].into_iter().enumerate() {
        keys(&mut c, k);
        let s0 = 1010 + 400 * i as u64;
        let (mut t, w) = ra(&mut c, 3 + i as u8, &mut z, s0, Some(0.01), both);
        let (sg, _) = due(&mut c, w, s0 + 5, true); c.fill(&mut t, sg, s0 + 6, 4, 290_000_000);
        c.clock(&mut z, s0 + 7, s0 + 7 + E1_GIVE_UP + 1);
        // (one flag: the size written down, 0.75, is the other size; "flag_size_both" at the window's own size: no other size, nothing to say)
        assert_eq!((c.ev("flag_size_alt").len(), c.ev("e1_exit").len(), c.p.bh90.fs98.e1_no.values().sum::<u64>() as usize, c.p.bh90.fs98.fol.len()), (alt, e1, e1, 0), "{k}, {}", if both { "both flags" } else { "one flag" });
    }
    assert!(c.ev("flag_size_alt").iter().all(|r| r["no"] == "no_sale" && r["cls"].is_string() && r["spend"].as_u64().is_some()));
}
/// ONE CONTROL FILE, read by SEER's part, the RECORD rules and this one: whatever changes in one edit works in any order
#[test]
fn dip98_one_control_file() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let pre = t93::pre_file("d98file");
    let base = format!(r#""sr1": "log", "sr1_preload": "{pre}", "rec_preload": "/nonexistent/rec_list.json", "ra_rec_gate": "log""#);
    let mult = r#", "rec_size_mult": 1.5"#;
    let ctl = super::super::dip65_tests::ctl_file("t98", &format!("{{{base}}}"));
    let mut a: Vec<&str> = RE_ON.to_vec(); a.extend(["--presend-live-wh-loss", "2:0.207", "--presend-live-wh-loss-mode", "sum", "--presend-live-ledger-control", ctl.as_str()]);
    let mut c = Ctx::new("d98file2", &a);
    // a new content: read by the parts' ticks in the given order
    let mut at = std::time::SystemTime::now();
    let mut edit = |c: &mut Ctx, j: &str, order: u8| {
        std::fs::write(&ctl, format!("{{{base}{j}}}")).unwrap();
        at += Duration::from_secs(5); std::fs::File::options().write(true).open(&ctl).unwrap().set_modified(at).unwrap();
        let back = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        c.p.bh90.rec.ctl.as_mut().unwrap().2 = back; c.p.bh90.fs98.ctl.as_mut().unwrap().2 = back; c.p.sr1.ctl.as_mut().unwrap().2 = back;
        for i in 0..3 { match (order + i) % 3 { 0 => c.p.fs98_tick(), 1 => c.p.rec91_ctl_check(false), _ => c.p.sr1_tick(0) } }
        c.drain();
    };
    // (dip91 holds a multiplier it finds at the first read, so the first file has none)
    edit(&mut c, "", 0);
    let mut edit = |c: &mut Ctx, j: &str, order: u8| edit(c, &format!("{mult}{j}"), order);
    for order in 0..3u8 {
        edit(&mut c, "", order);
        assert_eq!((c.p.bh90.fs98.eff.0, c.p.bh90.rec.eff.mult, c.p.sr1.b.on), (M3::Off, 1.5, order > 0), "order {order}: nothing of BOTH's part without a key of it; once on it stays until \"sr1\" is off (dip93)");
        edit(&mut c, r#", "flag_size": "log""#, order);
        assert_eq!((c.p.bh90.fs98.eff.0, c.p.bh90.rec.eff.mult, c.p.sr1.b.on), (M3::Log, 1.5, true), "order {order}: BOTH's part runs for the flags");
        edit(&mut c, r#", "flag_size": "live""#, order);
        assert_eq!((c.p.bh90.fs98.eff.0, c.p.bh90.rec.eff.mult, c.p.sr1.b.on), (M3::Live, 1.0, true), "order {order}: never both sizes");
        // the two swapped in ONE edit: never a moment with both
        let n = c.lines.len();
        edit(&mut c, r#", "flag_size": "nonsense", "flag_sizes": 1"#, order);
        assert_eq!((c.p.bh90.fs98.eff.0, c.p.bh90.rec.eff.mult), (M3::Live, 1.0));
        assert_eq!(c.lines[n..].iter().filter(|l| l.contains("REFUSED") && l.contains("dip98")).count(), 2, "{:?}", &c.lines[n..]);
    }
    let _ = std::fs::remove_file(&ctl); let _ = std::fs::remove_file(&pre);
}
trait Last { fn last_state(&self) -> String; }
impl Last for Ctx { fn last_state(&self) -> String { self.ev("flag_size_state").last().map_or(String::new(), |r| r["state"].as_str().unwrap().to_string()) } }

/// THE GOLDEN
#[test]
fn dip98_golden_absent_off_log_and_held() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch([0x5Au8; 32]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _g2 = rt.enter();
    let pre = t93::pre_file("d98gold");
    let with = |x: &str| format!("{}, {x}}}", CTL_R124ISH.trim_end().trim_end_matches('}'));
    let (d0, n0, arms0, fills0) = ra_digest(&golden_ra_lines(CTL_R124ISH).expect("testdata/presend_parity.json"));
    assert_eq!(d0, DIP63_GOLDEN_RA, "no key: dip92 byte for byte");
    let all = r#""flag_size_one": 0.6, "flag_size_both": 0.75, "flag_size_max": 0.8, "flag_size_arms": ["T2", "RA"], "flag_size_loss_cap": 0.3, "flag_size_max_fills": 100, "flag_size_one_log": 0.75,
        "e1_min_buyers": 4, "e1_before": 0.5, "e1_after": 0.6, "e1_hold_slots": 5, "e1_stop": 0.2"#;
    let (d, n, ..) = ra_digest(&golden_ra_lines(&with(&format!(r#""flag_size": "off", "e1_exit": "off", {all}"#))).unwrap());
    assert_eq!((d.as_str(), n), (DIP63_GOLDEN_RA, n0), "off with every key: nothing written");
    let sr = format!(r#""sr1": "log", "sr1_need": "both", "sr1_preload": "{pre}", "rec_preload": "/nonexistent/rec_list.json""#);
    for keys in [r#""flag_size": "log", "e1_exit": "log""#.to_string(), r#""flag_size": "live""#.to_string(), format!(r#""flag_size": "log", "e1_exit": "log", {all}, {sr}"#), format!(r#""flag_size": "live", "e1_exit": "log", {all}, {sr}"#), r#""e1_exit": "log""#.to_string()] {
        let (mut own, mut e1, mut fsz) = (0usize, 0usize, 0usize);
        let ps: Vec<(u8, Vec<String>)> = golden_ra_lines(&with(&keys)).unwrap().iter().map(|(t, lines)| (*t, lines.iter().filter_map(|l| {
            if let Some(j) = l.strip_prefix("R ") {
                let v: serde_json::Value = serde_json::from_str(j).unwrap();
                let e = v["ev"].as_str().unwrap_or("");
                if e.starts_with("flag_size_") || e == "e1_exit" || v.get("dip98").is_some() { own += 1; e1 += (e == "e1_exit") as usize; return None; }
                if ["sr1_", "rec1_", "rec_"].iter().any(|k| e.starts_with(k)) || ["dip90", "dip91", "dip92"].iter().any(|k| v.get(k).is_some()) { return None; }
                Some(format!("R {}", match cut_key(j, "fsz") { Some(x) => { fsz += 1; x } None => j.to_string() }))
            } else if let Some(j) = l.strip_prefix("F ") {
                let mut x = j.to_string();
                for k in ["dip91_rec", "dip92_recon", "dip90_seer", "dip98_flag_size"] { x = cut_key(&x, k).unwrap_or(x); }
                Some(format!("F {x}"))
            } else if l.starts_with("L ") {
                if l.contains("LEDGER MODES dip98") || l.contains("FLAG SIZE") { own += 1; return None; }
                if ["LEDGER MODES dip90", "LEDGER MODES dip91", "LEDGER MODES dip92", "LEDGER MODES dip93"].iter().any(|k| l.contains(k)) || ["L SR1 status", "L BOTH status", "L REC1 status", "L REC status", "L   REC ", "L   SEER", "L   BOTH"].iter().any(|k| l.starts_with(k)) { return None; }
                let mut x = l.clone();
                if let Some(i) = x.find(" | SR1 ") { let rest = x[i + 3..].find(" | ").map(|k| x[i + 3 + k..].to_string()).unwrap_or_default(); x = format!("{}{rest}", &x[..i]); }
                Some(x)
            } else { Some(l.clone()) }
        }).collect())).collect();
        let (d, n, arms, fills) = ra_digest(&ps);
        eprintln!("dip98 golden, {}: {n} lines after the cut ({own} own records / lines out, {e1} of them e1_exit; {fsz} \"fsz\" fields; {arms} re-arm arms, {fills} re-arm fills), sha256 {d}", &keys[..50.min(keys.len())]);
        // (for a look: DIP98_DUMP=<dir> writes both sides)
        if let Ok(dir) = std::env::var("DIP98_DUMP") { for (n, v) in [("base", golden_ra_lines(CTL_R124ISH).unwrap()), ("got", ps.clone())] { std::fs::write(format!("{dir}/{n}.txt"), v.iter().map(|(t, l)| format!("== {t}\n{}\n", l.join("\n"))).collect::<String>()).unwrap(); } }
        assert!(own >= 2 && (arms, fills) == (arms0, fills0));
        assert_eq!(e1 > 0, keys.contains(r#""e1_exit": "log""#), "{keys}: E1's records only with its key");
        assert_eq!(d, DIP63_GOLDEN_RA, "{keys} must not change any other record");
    }
    let _ = std::fs::remove_file(&pre);
}

/// THE FLAGS, slot by slot, as a run has them
#[test]
fn dip98_flags_of_a_windows_slots() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = up("d98flags", &RE_ON);
    let mut z = c.token(90, 1000, &[]);
    keys(&mut c, r#""flag_size": "log""#);
    let (t, w) = ra(&mut c, 3, &mut z, 1010, Some(0.01), true);
    // slot 1015: SEER's decision of 1013 rules 1015..1017, the rivals of 1013 are REC2 of 1015 and still in REC5 of 1016
    let f = c.p.sh.f47.fs98.get(w, 1015).unwrap();
    assert_eq!((f.cls, f.score, f.st), (Cls::Both, 0.01, 1013));
    assert!((f.str_ - 0.051).abs() < 1e-6, "{f:?}");
    assert_eq!((cls(&c, w, 1016), cls(&c, w, 1017), cls(&c, w, 1014)), (Some("s2"), None, Some("none")), "the next slot is known a slot ahead; its REC2 (1014) is empty");
    let (_, a) = due(&mut c, w, 1015, true);
    let a = a.unwrap();
    assert_eq!((a.f.cls, a.base, a.want, a.used, a.why, a.ra), (Cls::Both, 300_000_000, 750_000_000, 300_000_000, "log", true));
    // one flag: today's size; what 0.75 would be is on the record
    let (_, a) = due(&mut c, w, 1016, true);
    let a = a.unwrap();
    assert_eq!((a.f.cls, a.want, a.used, a.one_at, a.why), (Cls::S2, 300_000_000, 300_000_000, 750_000_000, ""));
    assert_eq!(a.json()["one_at"], 750_000_000);
    // a slot nobody computed
    assert_eq!(due(&mut c, w, 1017, true).1.map(|a| (a.f.cls, a.used, a.why)), Some((Cls::Na, 300_000_000, "no_state")));
    // rivals again, SEER's word gone (it was of 1013: rules until 1017): the record alone
    c.both(&t.mint, 1016); c.clock(&mut z, 1016, 1018);
    assert_eq!((cls(&c, w, 1017), cls(&c, w, 1018)), (Some("s2"), Some("rec")));
    // the token's own cells for both halves off
    c.clock(&mut z, 1019, 1020);
    assert_eq!(cls(&c, w, 1020), Some("none"));
    // every try is counted under its class
    assert_eq!([Cls::Both, Cls::S2, Cls::Na].map(|k| c.p.bh90.fs98.by[1][k as usize][0].tries), [1, 1, 1]);
    // a low score, no score: no S2
    let (_, w2) = ra(&mut c, 4, &mut z, 1030, Some(-9.0), true);
    assert_eq!(cls(&c, w2, 1035), Some("rec"));
    let (_, w3) = ra(&mut c, 5, &mut z, 1050, Some(0.01), false);
    assert_eq!(cls(&c, w3, 1055), Some("s2"));
    // NO FLAG AT ALL while an input is missing: not "one flag" from the half that works
    for (k, name) in [(0, "model_old"), (1, "records_closed"), (2, "records_closed")] {
        let s0 = 1070 + 20 * k;
        let (_, w) = ra(&mut c, 10 + k as u8, &mut z, s0, Some(0.01), true);
        assert_eq!(due(&mut c, w, s0 + 5, true).1.unwrap().f.cls, Cls::Both);
        match k { 0 => c.p.sr1.b.hold = Some("model_old"), 1 => c.p.sh.f47.rec.list_ok.store(false, Ordering::Relaxed), _ => c.p.sh.f47.rec.last_ns.store(1, Ordering::Relaxed) }
        c.p.fs98_state();
        let a = due(&mut c, w, s0 + 5, true).1.unwrap();
        assert_eq!((a.f.cls, a.used, a.want, a.one_at, a.why), (Cls::Na, 300_000_000, 300_000_000, 0, name), "case {k}");
        c.p.sr1.b.hold = None; c.p.sh.f47.rec.list_ok.store(true, Ordering::Relaxed); c.p.sh.f47.rec.last_ns.store(arbx::fast::mono_ns(), Ordering::Relaxed);
        c.p.fs98_state(); c.drain();
    }
    // the arms' list: another arm's try keeps its class and today's size
    keys(&mut c, r#""flag_size": "log", "flag_size_arms": ["T2"]"#);
    let (_, w) = ra(&mut c, 20, &mut z, 1200, Some(0.01), true);
    assert_eq!(due(&mut c, w, 1205, true).1.map(|a| (a.f.cls, a.want, a.why)), Some((Cls::Both, 300_000_000, "arm")));
    // off: nothing is judged; a window armed before the key is not known
    keys(&mut c, ""); assert!(c.p.sh.f47.fs98.judge(w, 1, 1205, true, 300_000_000, |_| true).is_none());
    keys(&mut c, r#""flag_size": "log""#); assert!(c.p.sh.f47.fs98.judge(w, 1, 1205, true, 300_000_000, |_| true).is_none());
}

/// THE MONEY PATH: two sizes in one window, one fill; what it cost, what the records and totals say; the stops; nothing below today's size
#[test]
fn dip98_two_sizes_one_fill_and_the_caps() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = up("d98money", &RE_ON);
    let mut z = c.token(90, 1000, &[]);
    live(&mut c, r#""flag_size_loss_cap": 0.05, "flag_size_max_fills": 2"#);
    let (mut t, w) = ra(&mut c, 3, &mut z, 1010, Some(0.01), true);
    let (small, a0) = due(&mut c, w, 1017, true);
    assert_eq!((a0.unwrap().used, c.p.w_spend(w)), (300_000_000, 300_000_000));
    let (big, a1) = due(&mut c, w, 1015, true);
    let a1 = a1.unwrap();
    assert_eq!((a1.used, a1.why, c.p.w_spend(w)), (750_000_000, "", 750_000_000), "in flight counts at the largest spend signed");
    // the balance holds today's size only: the try is not lost
    assert_eq!(due(&mut c, w, 1015, false).1.map(|a| (a.want, a.used, a.why)), Some((750_000_000, 300_000_000, "balance")));
    // the big one fills
    let open0 = ACCT.open.load(Ordering::SeqCst);
    let e = c.fill(&mut t, big, 1016, 9, 740_000_000);
    let p = &c.p.pos[&t.mint];
    assert_eq!((p.spend, p.w, p.tokens, p.buys.len()), (750_000_000, w, e.tok, 1));
    let b = &p.buys[0];
    assert_eq!(b.cost, 750_000_000 + b.fee + b.tip + T22_ATA_RENT, "the position's cost is the spend really used");
    assert_eq!(ACCT.open.load(Ordering::SeqCst) - open0, b.cost, "what the kill switch counts as open");
    let f = c.ev("presend_live_fill").pop().unwrap();
    assert_eq!((f["spend"].as_u64(), f["fsz"]["cls"].as_str(), f["fsz"]["used"].as_u64(), f["fsz"]["base"].as_u64(), f["fsz"]["slot"].as_u64()), (Some(750_000_000), Some("both"), Some(750_000_000), Some(300_000_000), Some(1015)));
    // the small one of the same window lands behind it: its token-account create fails, nothing is bought (one fill a window)
    let x0 = c.p.pos[&t.mint].buys.len();
    let ls = c.launches.clone();
    let ar = arbx::feeds::Arrival { feed: 0, slot: 1016, t_rx: 1, t_decoded: 1, executed: Some(false), tx: arbx::tx::Tx { sig: small, keys: vec![USER], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: None };
    c.p.on_arrival(&ar, 1016); drop(ls);
    c.p.fs98_failed(w, a0.unwrap().n, 90_000); c.drain();
    assert_eq!((c.p.pos[&t.mint].buys.len(), c.ev("presend_live_fill").len()), (x0, 1));
    let by = |c: &Ctx, k: Cls, b: usize| c.p.bh90.fs98.by[1][k as usize][b];
    assert_eq!((by(&c, Cls::Both, 1).fills, by(&c, Cls::Both, 1).spend, by(&c, Cls::Both, 1).tries, by(&c, Cls::Both, 0).tries), (1, 750_000_000, 1, 1));
    // the result: -0.02 on the enlarged fill; under the loss cap
    let sh = c.p.sh.clone();
    let rz = |c: &mut Ctx, w: u64, pnl: i64| { let d = c.p.fs98_done(w).unwrap(); let mut r = serde_json::json!({"ev": "presend_live_realized", "w": w, "pnl": pnl}); realized(&d, &mut r, &sh.f47.fs98, pnl); c.p.fs98_tick(); c.drain(); r };
    let r = rz(&mut c, w, -20_000_000);
    assert_eq!((r["fsz"]["used"].as_u64(), r["fsz"]["cls"].as_str()), (Some(750_000_000), Some("both")));
    assert_eq!((c.p.bh90.fs98.big_n, c.p.bh90.fs98.big_pnl, c.p.bh90.fs98.eff.0), (1, -20_000_000, M3::Live));
    // a base-size fill's loss does not count against the part
    let (mut t2, w2) = ra(&mut c, 4, &mut z, 1100, Some(-9.0), false);
    let (sg, a) = due(&mut c, w2, 1105, true); assert_eq!(a.map(|a| (a.f.cls, a.used)), Some((Cls::None, 300_000_000)));
    c.fill(&mut t2, sg, 1106, 3, 290_000_000); rz(&mut c, w2, -90_000_000);
    assert_eq!((c.p.bh90.fs98.big_n, c.p.bh90.fs98.eff.0, by(&c, Cls::None, 0).pnl), (1, M3::Live, -90_000_000));
    assert!(c.ev("presend_live_fill").pop().unwrap()["spend"] == 300_000_000);
    // THE LOSS CAP: back to log, held, said; tries at today's size at once
    let (mut t3, w3) = ra(&mut c, 5, &mut z, 1200, Some(0.01), true);
    rz(&mut c, w, -30_000_000);
    assert_eq!((c.p.bh90.fs98.eff.0, c.p.bh90.fs98.budget, c.ev("flag_size_budget").len()), (M3::Log, Some(K_LOSS), 1));
    assert!(c.lines.iter().any(|l| l.contains("*** FLAG SIZE STOP REACHED (flag_size_loss_cap")) && c.cmds.iter().any(|x| matches!(x, Cmd::Alert { .. })));
    assert_eq!(due(&mut c, w3, 1205, true).1.map(|a| (a.f.cls, a.used, a.why)), Some((Cls::Both, 300_000_000, "log")));
    keys(&mut c, r#""flag_size": "live", "flag_size_loss_cap": 1.0, "flag_size_max_fills": 2"#); assert_eq!(c.p.bh90.fs98.eff.0, M3::Log, "held after a stop");
    // THE FILL CAP: the second enlarged fill is the last one
    keys(&mut c, r#""flag_size": "log""#); keys(&mut c, r#""flag_size": "live", "flag_size_loss_cap": 1.0, "flag_size_max_fills": 2"#); assert_eq!(c.p.bh90.fs98.eff.0, M3::Live);
    let (sg, a) = due(&mut c, w3, 1205, true); assert_eq!(a.unwrap().used, 750_000_000);
    c.fill(&mut t3, sg, 1206, 3, 740_000_000);
    assert_eq!((c.p.bh90.fs98.big_n, c.p.bh90.fs98.eff.0, c.p.bh90.fs98.budget), (2, M3::Log, Some(K_FILLS)));
    // run_end
    let fin = c.p.finish(1300, None)["dip98_flag_size"].clone();
    assert_eq!((fin["big"]["fills"].as_u64(), fin["by"]["ra"]["both"]["big"]["fills"].as_u64(), fin["by"]["ra"]["none"]["base"]["pnl"].as_i64(), fin["budget"].as_str(), fin["mode"].as_str()), (Some(2), Some(2), Some(-90_000_000), Some(K_FILLS), Some("log")), "{fin}");
}

/// "rec_size_mult" is ignored while the file asks for "live": held at log, live, and after a stop; never multiplied; back when "live" is gone
#[test]
fn dip98_rec_size_mult_is_ignored_while_live_is_asked() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = up("d98mult", &RE_ON);
    let m = r#""ra_rec_gate": "log", "rec_size_mult": 1.5"#;
    rkeys(&mut c, r#""ra_rec_gate": "log""#); rkeys(&mut c, m); c.list();
    let mut z = c.token(90, 1000, &[]);
    let (_, w) = ra(&mut c, 3, &mut z, 1010, Some(0.01), true);
    assert_eq!(due(&mut c, w, 1015, true).1, None, "no key of this part");
    assert_eq!(c.p.w_spend(w), 450_000_000, "dip91's own bigger try");
    // held at log: the multiplier is off already, said once
    keys(&mut c, r#""flag_size": "live""#);
    let eff = |c: &Ctx| c.p.bh90.rec.eff.mult;
    assert_eq!((eff(&c), c.p.bh90.fs98.eff.0, c.lines.iter().filter(|l| l.contains("\"rec_size_mult\" 1.5 IS IGNORED")).count()), (1.0, M3::Log, 1));
    let (_, w) = ra(&mut c, 4, &mut z, 1030, Some(0.01), true);
    assert_eq!(due(&mut c, w, 1035, true).1.map(|a| (a.base, a.used, a.why)), Some((300_000_000, 300_000_000, "log")));
    rkeys(&mut c, r#""ra_rec_gate": "log", "rec_size_mult": 1.6"#); assert_eq!(eff(&c), 1.0, "a change of dip91's keys does not bring it back");
    rkeys(&mut c, m);
    keys(&mut c, r#""flag_size": "log""#); assert_eq!(eff(&c), 1.5, "log alone leaves dip91's size as it is");
    let (_, w) = ra(&mut c, 5, &mut z, 1050, Some(0.01), true);
    assert_eq!(due(&mut c, w, 1055, true).1.map(|a| (a.base, a.used, a.want)), Some((450_000_000, 450_000_000, 750_000_000)));
    keys(&mut c, r#""flag_size": "live", "flag_size_max_fills": 1"#); assert_eq!((eff(&c), c.p.bh90.fs98.eff.0), (1.0, M3::Live));
    let (mut t, w) = ra(&mut c, 6, &mut z, 1070, Some(0.01), true);
    let (sg, a) = due(&mut c, w, 1075, true); assert_eq!(a.map(|a| (a.base, a.used)), Some((300_000_000, 750_000_000)), "never multiplied");
    c.fill(&mut t, sg, 1076, 3, 740_000_000);
    assert_eq!((c.p.bh90.fs98.budget, c.p.bh90.fs98.eff.0, eff(&c)), (Some(K_FILLS), M3::Log, 1.0), "a stop does not switch another size increase on");
    keys(&mut c, ""); assert_eq!(eff(&c), 1.5);
}

/// E1'S LOG AND THE OTHER SIZE: a fill, trades beside it, the timer's sale, trades behind it; the records against the replay of the same path
#[test]
fn dip98_e1_and_the_other_size_after_a_fill() {
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    arbx::feeds::own_fail_watch(USER);
    let mut c = up("d98e1", &RE_ON);
    let mut z = c.token(90, 1000, &[]);
    keys(&mut c, r#""flag_size": "log", "e1_exit": "log""#);
    let sells = |c: &Ctx| c.cmds.iter().filter(|x| matches!(x, Cmd::Sell { .. })).count();
    for (k, n_beside, one) in [(3u8, 4u8, false), (4, 3, false), (5, 4, true)] {
        let s0 = 1010 + 100 * (k as u64 - 3);
        let (mut t, w) = ra(&mut c, k, &mut z, s0, Some(0.01), !one);
        let (sg, a) = due(&mut c, w, s0 + 5, true);
        assert_eq!(a.unwrap().f.cls, if one { Cls::S2 } else { Cls::Both });
        let mut trs: Vec<(f64, bool, u64, u64, u8)> = Vec::new();
        // two buyers in our landing slot ahead of us (places 1, 2), then us at 4, the others behind at 5, 6; the slot has 9 places
        let ls = s0 + 6;
        for i in 0..2u8 { let e = t.buy([0x40 + i; 32], S / 10); c.tx(ls, 1 + i as u64, vec![e], vec![]); }
        let v0 = t.v;
        let f = c.fill(&mut t, sg, ls, 4, 290_000_000);
        // (its take-profit / stop far enough away: the timer sells)
        let pid = c.p.pos[&t.mint].pid; c.p.f47.px.insert(pid, (0, 0.5, 0.5));
        let part = |i: u64| i as f64 / 10.0;
        for i in 2..n_beside { let e = t.buy([0x40 + i; 32], S / 5); trs.push((part(3 + i as u64) - part(4), true, e.sol, e.tok, i - 2)); c.tx(ls, 3 + i as u64, vec![e], vec![]); }
        // the slot's last place, and the next slot's (9 places too)
        c.clock_at(&mut z, ls, 9);
        assert_eq!(sells(&c), k as usize - 3, "the exit is the run's own timer");
        // the next slot: a buy, OUR sale at place 6, a sell behind it; then nothing until 4 slots later
        let nb = (n_beside - 2) as u8;
        let e = t.buy([0x50; 32], S / 2); trs.push((1.0 + part(2) - part(4), true, e.sol, e.tok, nb)); c.tx(ls + 1, 2, vec![e], vec![]);
        let my = t.sell_tok(USER, f.tok); let out = my.sol; c.tx_sig(ls + 1, 6, [k; 64], USER, vec![my], vec![]);
        let e = t.sell_tok(X, 0); let _ = e;
        let e = t.buy([0x51; 32], S * 2); trs.push((1.0 + part(8) - part(4), true, e.sol, e.tok, nb + 1)); c.tx(ls + 1, 8, vec![e], vec![]);
        let q = trs.iter().filter(|x| x.4 == nb).map(|x| x.3).sum::<u64>();
        c.clock_at(&mut z, ls + 1, 9);
        let e = t.sell_tok([0x50; 32], q); trs.push((3.0 + part(5) - part(4), false, e.sol, e.tok, nb)); c.tx(ls + 3, 5, vec![e], vec![]);
        c.clock_at(&mut z, ls + 3, 9);
        let sell = c.cmds.iter().rev().find_map(|x| if let Cmd::Sell { pid, .. } = x { Some(*pid) } else { None }).expect("the run's own timer sold");
        assert_eq!(sells(&c), k as usize - 2);
        assert!(c.ev("e1_exit").len() == k as usize - 3, "not before its 5 slots are over");
        for s in ls + 4..=ls + 8 { c.clock_at(&mut z, s, 9); }
        let n = k as usize - 2;
        wait(&mut c, |c| c.ev("e1_exit").len() == n && c.p.bh90.fs98.e1.iter().map(|x| x.n).sum::<u64>() == n as u64, "the fill's records");
        let r = c.ev("e1_exit").pop().unwrap();
        // the same path, by hand
        let p = Path { v0: v0 as f64, x: f.sol as f64, xs: 1.0 + part(6) - part(4), nw: nb as usize + 2, tr: trs.iter().map(|t| Tr { pos: t.0, buy: t.1, sol: t.2 as f64, tok: t.3 as f64, w: t.4 as usize }).collect() };
        let fr = 0.0125;
        assert_eq!((r["w"].as_u64(), r["n_slot"].as_u64(), r["n_win"].as_u64(), r["hit"].as_bool(), r["rule"].as_bool(), r["cls"].as_str()), (Some(w), Some(n_beside as u64), Some(n_beside as u64), Some(n_beside >= 4), Some(n_beside >= 4), Some(if one { "s2" } else { "both" })), "{r}");
        assert_eq!((r["sale_slot"].as_u64(), r["sale_idx"].as_u64(), r["out"].as_u64(), r["spend"].as_u64()), (Some(ls + 1), Some(6), Some(out), Some(300_000_000)));
        assert!(r["why"].as_str().unwrap().starts_with("time"), "{r}");
        for (nm, ca) in [("plain", false), ("cautious", true)] { let (g, e) = (r[nm].as_i64().unwrap(), p.e1(5.0, 0.2, fr, ca)); assert!((g as f64 - e).abs() < 2.0, "{nm}: {g} v {e}"); }
        assert_eq!(r["after5"], serde_json::json!({"buy_sol": 2 * S, "sell_sol": trs.last().unwrap().2, "buys": 1, "sells": 1}));
        // the other size: at log a flagged fill's 0.75, one flag's written-down 0.75
        let a = c.ev("flag_size_alt").pop().unwrap();
        assert_eq!((a["w"].as_u64(), a["at"].as_u64()), (Some(w), Some(750_000_000)));
        for (nm, ca) in [("plain", false), ("cautious", true)] { let (g, e) = (a[nm].as_i64().unwrap(), p.at_size(p.x * 2.5, fr, ca)); assert!((g as f64 - e).abs() < 2.0, "{nm}: {g} v {e}"); }
        assert!(a["plain"].as_i64() >= a["cautious"].as_i64());
        // the position is done: the token's window may come again
        c.p.on_msg(PsMsg::Sold(t.mint, sell, 1, t93::sold(Some(ls + 2), &["S1"], f.tok)), &|_| false); c.drain();
    }
    let g = &c.p.bh90.fs98;
    assert_eq!((g.e1[0].n, g.e1[1].n, g.alt[1][0].n, g.alt[1][1].n, g.fol.len()), (2, 1, 2, 1, 0));
    // the status record and line
    c.p.bh90.fs98.status_at = None; c.p.fs98_tick(); c.drain();
    let st = c.ev("flag_size_status").pop().unwrap();
    assert_eq!((st["e1"]["rule"]["n"].as_u64(), st["by"]["ra"]["both"]["alt"]["n"].as_u64(), st["mode"].as_str(), st["state"].as_str()), (Some(2), Some(2), Some("log"), Some("ok")), "{st}");
    assert!(c.lines.iter().any(|l| l.contains("FLAG SIZE status: LOG state ok | both: 2 tries 2 fills")), "{:?}", c.lines.last());
    // a fill whose sale never shows is given up; one that was sold in parts has no pair
    let (mut t, w) = ra(&mut c, 7, &mut z, 1500, Some(0.01), true);
    let (sg, _) = due(&mut c, w, 1505, true); let f = c.fill(&mut t, sg, 1506, 4, 290_000_000);
    c.clock(&mut z, 1507, 1507 + E1_GIVE_UP + 1);
    assert_eq!((c.ev("e1_exit").pop().unwrap()["no"].as_str(), c.p.bh90.fs98.fol.len()), (Some("no_sale"), 0));
    let _ = f;
    let (mut t, w) = ra(&mut c, 8, &mut z, 1800, Some(0.01), true);
    let (sg, _) = due(&mut c, w, 1805, true); let f = c.fill(&mut t, sg, 1806, 4, 290_000_000);
    for i in 0..2 { let e = t.sell_tok(USER, f.tok / 2); c.tx_sig(1807 + i, 3, [0xF0 + i as u8; 64], USER, vec![e], vec![]); }
    c.clock(&mut z, 1809, 1830);
    assert_eq!(c.ev("e1_exit").pop().unwrap()["no"], "parts");
    assert_eq!(c.p.bh90.fs98.e1_no, [("no_sale", 1u64), ("parts", 1)].into_iter().collect());
    if let Ok(p) = std::env::var("DIP98_RECS_OUT") {
        let fin = c.p.finish(1900, None); let mut v = c.recs.clone(); v.push(serde_json::json!({"ev": "run_end", "presend_live": fin}));
        std::fs::write(p, v.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    }
}
trait ClockAt { fn clock_at(&mut self, z: &mut t93::Tk, s: u64, idx: u64); }
impl ClockAt for Ctx { fn clock_at(&mut self, z: &mut t93::Tk, s: u64, idx: u64) { let e = z.buy([0x2F; 32], 1_000_000); self.tx(s, idx, vec![e], vec![]); } }

// ---------------------------------------------------------------------------------------------------------------- the sender thread
/// the part as its main loop would set it: mode, sizes; `f` = the flags of `slot` and the next ones for window `id`
fn set(sh: &Shared, mode: u8, one: u64, both: u64) { let g = &sh.f47.fs98; for (a, v) in [(&g.one, one), (&g.both, both), (&g.max, 800_000_000), (&g.one_log, 750_000_000), (&g.cap, CAP)] { a.store(v, Ordering::Relaxed); } g.arms.store(3, Ordering::Relaxed); g.state.store(S_OK, Ordering::Release); g.mode.store(mode, Ordering::Release); }
fn fl(cls: Cls) -> Fl { Fl { cls, score: 0.01, st: 7, str_: 0.05 } }
fn what(r: &serde_json::Value) -> serde_json::Value { let mut o = r.as_object().unwrap().clone(); for k in ["t", "build_us", "write_us", "bh_age_ms", "sp1", "rec", "tag", "fsz"] { o.remove(k); } o.into() }

/// THE SAME TRANSACTIONS at log, and live with sizes that equal today's; a bigger one is exactly the transaction composed without the sender
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip98_sender_thread_sizes() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 980_000;
    t94::book(Z);
    let cases: Vec<(u64, u8, usize, Cls)> = [0u8, 1].iter().flat_map(|a| (0..6usize).flat_map(move |c| [Cls::Both, Cls::Rec, Cls::None].into_iter().enumerate().map(move |(i, k)| (9_800_000 + *a as u64 * 1000 + c as u64 * 10 + i as u64, *a, c, k)))).collect();
    let mut runs = Vec::new();
    // (mode, one flag, both flags): no part | log with bigger sizes | live, today's size | live
    for (mode, one, both) in [(0u8, 0u64, 750_000_000u64), (1, 600_000_000, 750_000_000), (2, 490_000_000, 490_000_000), (2, 0, 750_000_000)] {
        let mut t = t94::Th::new(t94::cfg_of(&["--presend-live-max-per-sec", "1000", "--presend-live-path-max-per-sec", "1000"]), [None; 3]).await;
        set(&t.p.sh, mode, one, both);
        let mut out = Vec::new();
        let mut used: FxHashMap<String, usize> = FxHashMap::default();
        for (id, arm, c, k) in &cases {
            let slot = t94::at(Z, *c, 5 + (id % 10) * 3 + *arm as u64 * 20);
            assert!(t.p.sh.f47.fs98.put(*id));
            for s in slot..slot + 3 { t.p.sh.f47.fs98.set(*id, s, &fl(*k)); }
            let w0 = t.win(*id, *arm, slot, true);
            let v = t.alone(*id, *arm, slot, true, 6);
            t.p.sh.f47.fs98.free(*id);
            for r in &v {
                let big = mode == 2 && both > 490_000_000 && *k == Cls::Both;
                let spend = if big { 750_000_000 } else { 490_000_000 };
                assert_eq!(r["spend"].as_u64(), Some(spend), "{r}");
                if mode == 0 { assert!(r.get("fsz").is_none()); } else { assert_eq!((r["fsz"]["cls"].as_str(), r["fsz"]["used"].as_u64(), r["fsz"]["base"].as_u64()), (Some(k.s()), Some(spend), Some(490_000_000)), "{r}"); }
                // the limit: today's price; the least tokens for the spend really used
                let (q, lim, _) = pl::limit_min_out(w0.vsol, w0.vtok, spend, w0.fr, t.cfg.drop).unwrap();
                assert_eq!((r["min_out"].as_u64(), r["lim"].as_f64()), (Some(q), Some(lim)), "{r}");
                let lane = r["path"].as_str().unwrap().to_string();
                let u = used.entry(lane.clone()).or_default();
                let tip = t.tips[&lane][*u % t.tips[&lane].len()]; *u += 1;
                let w = SWin { spend, ..w0.clone() };
                assert_eq!(r["sig"].as_str().unwrap(), t.want(&w, r, r["cu_price"].as_u64().unwrap(), tip), "the transaction composed without the sender: {r}");
            }
            out.extend(v.iter().map(what));
        }
        // the notes are there before the tries (the main loop reads them first)
        let notes: Vec<T98> = t.p.sh.f47.fs98.rx.try_iter().collect();
        assert_eq!(notes.is_empty(), mode == 0);
        t.end();
        runs.push(out);
    }
    for k in [1, 2] { for (a, b) in runs[0].iter().zip(&runs[k]) { assert_eq!(a, b, "run {k}: not the same transaction"); } }
    let diff = runs[0].iter().zip(&runs[3]).filter(|(a, b)| a != b).count();
    assert_eq!(diff, cases.iter().filter(|c| c.3 == Cls::Both).count() * 6, "only the tries with both flags are another transaction");
    eprintln!("dip98 sender: {} tries a run ({} windows, T2 and RE-ARM, six leader clients): log and equal sizes = the same signatures; live: {diff} tries at 0.75, each the transaction composed without the sender", runs[0].len(), cases.len());
    lat::test_book(0, None);
}

/// ONE WINDOW, THE FLAGS CHANGE BETWEEN SLOTS: each slot's tries at their own size, each min-out with its own spend; the balance; the pace
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dip98_sender_thread_two_sizes_in_one_window() {
    let _g = crate::audit_tests::BH_GLOBALS.lock().unwrap_or_else(|e| e.into_inner());
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    const Z: u64 = 985_000;
    t94::book(Z);
    let mut t = t94::Th::new(t94::cfg_of(&["--presend-live-max-per-sec", "1000", "--presend-live-path-max-per-sec", "1000"]), [None; 3]).await;
    set(&t.p.sh, 2, 0, 750_000_000);
    let (id, s0) = (9_850_001u64, Z + 10);
    let sh = t.sh();
    assert!(sh.f47.fs98.put(id));
    for (i, k) in [Cls::None, Cls::Both, Cls::S2, Cls::Both, Cls::Both].into_iter().enumerate() { sh.f47.fs98.set(id, s0 + i as u64, &fl(k)); }
    let w = t.win(id, 0, s0, true);
    sh.slot.store(s0, Ordering::Relaxed);
    let now = arbx::fast::mono_ns();
    t.push(SWin { st_ns: now, pace: pl::Pace::with_front(now, 6, 400_000_000, Some((6, 12))), ..w.clone() });
    let bal0 = ACCT.bal.load(Ordering::SeqCst);
    for i in 0..5u64 {
        // the last slot: the balance holds 0.49 and not 0.75
        if i == 4 { ACCT.bal.store(600_000_000 + ACCT.reserved.load(Ordering::SeqCst), Ordering::SeqCst); }
        sh.slot.store(s0 + i, Ordering::Relaxed);
        t.run(220);
    }
    ACCT.bal.store(bal0, Ordering::SeqCst);
    sh.wins.lock().unwrap().retain(|x| x.id != id);
    t.run(5);
    for (i, spend, why) in [(0u64, 490_000_000u64, None), (1, 750_000_000, None), (2, 490_000_000, None), (3, 750_000_000, None), (4, 490_000_000, Some("balance"))] {
        let v = t.in_slot(id, s0 + i);
        // (the slot's first try can stand on either side of the change)
        assert!(v.len() >= 4, "slot {i}: {} tries", v.len());
        for r in &v {
            if i == 4 && r["fsz"]["why"].is_null() { continue; }
            assert_eq!((r["spend"].as_u64(), r["fsz"]["why"].as_str()), (Some(spend), why), "slot {i}: {r}");
            assert_eq!(r["min_out"].as_u64(), Some(pl::limit_min_out(w.vsol, w.vtok, spend, w.fr, t.cfg.drop).unwrap().0));
        }
    }
    let sizes: std::collections::BTreeSet<u64> = t.tries(id).iter().map(|r| r["spend"].as_u64().unwrap()).collect();
    assert_eq!(sizes.into_iter().collect::<Vec<_>>(), vec![490_000_000, 750_000_000]);
    t.end();
    lat::test_book(0, None);
}

/// THE ADDED SENDER TIME, measured: a due try's judgement with a writer changing the cells beside it (limit: 20 us at p99); the cell is never torn
#[test]
fn dip98_judge_speed_and_no_torn_reads() {
    let sh = Arc::new(Fs98Sh::default());
    { let g = &sh; for (a, v) in [(&g.both, 750_000_000u64), (&g.max, 800_000_000), (&g.one_log, 750_000_000), (&g.cap, CAP)] { a.store(v, Ordering::Relaxed); } g.arms.store(3, Ordering::Relaxed); g.state.store(S_OK, Ordering::Release); g.mode.store(2, Ordering::Release); }
    // 60 windows open: more than a run has (r144: 5 at once at most)
    for id in 1..=60u64 { assert!(sh.put(id)); for s in 100..104 { sh.set(id, s, &fl(Cls::Both)); } }
    let quit = Arc::new(AtomicBool::new(false));
    let wr = { let (sh, quit) = (sh.clone(), quit.clone()); std::thread::spawn(move || { let mut i = 0u64; while !quit.load(Ordering::Relaxed) { i += 1; let c = if i % 2 == 0 { Cls::Both } else { Cls::None }; let x = i as f64; sh.set(60, 100, &Fl { cls: c, score: x, st: i, str_: x }); } i }) };
    let mut v = Vec::with_capacity(400_000);
    let (mut na, mut seen) = (0u32, [0u32; 5]);
    for i in 0..400_000u32 {
        let t0 = Instant::now();
        let t = sh.judge(60, i, 100, i % 2 == 0, 490_000_000, room).unwrap();
        v.push(t0.elapsed().as_nanos() as u32);
        seen[t.f.cls as usize] += 1;
        if t.f.cls == Cls::Na { na += 1; } else { assert!(t.f.score == t.f.st as f64 && t.f.score == t.f.str_ || t.f.st == 7, "a torn cell: {t:?}"); assert_eq!(t.f.cls == Cls::Both, t.used > t.base); if t.f.st != 7 { assert_eq!(t.f.cls == Cls::Both, t.f.st % 2 == 0, "{t:?}"); } }
    }
    quit.store(true, Ordering::Relaxed);
    let w = wr.join().unwrap();
    v.sort_unstable();
    eprintln!("dip98 judge: one due try p50 {} ns, p99 {} ns, p99.9 {} ns, max {} ns with {w} writes beside it; not readable in time {na} of {}", v[200_000], v[396_000], v[399_600], v[399_999], v.len());
    assert!(v[396_000] < 20_000, "p99 {} ns", v[396_000]);
    assert!(seen[0] > 0 && seen[3] > 0);
    // an unknown window, a full slab
    assert!(sh.judge(999, 1, 100, false, 1, room).is_none());
    for id in 61..=NW as u64 { assert!(sh.put(id)); }
    assert!(!sh.put(5000));
    sh.free(61); assert!(sh.put(5000) && sh.get(5000, 100).is_none(), "a reused place starts empty");
}
/// (ignored: it needs the tape) THE FLAGS OVER A DAY OF THE TAPE, as the engine has them, for a list of (token, slot): DIP98_E2E = the directory with
/// meta.txt (dip93's format) and want.txt ("<token's first 8 bytes> <slot> f|t"): f = one of our real tries: its window is registered two slots before, its cell read by
/// the sender's own function at the slot; t = a row of HOLDON's slot table. -> flags98.txt
#[test]
#[ignore]
fn dip98_flags_e2e_replay() {
    use arbx::dip::{CreateEvent, TradeEvent};
    use std::io::Write as _;
    let Ok(dir) = std::env::var("DIP98_E2E") else { eprintln!("DIP98_E2E not set"); return };
    let _acct = ACCT_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let meta: Vec<Vec<String>> = std::fs::read_to_string(format!("{dir}/meta.txt")).unwrap().lines().map(|l| l.split_whitespace().map(String::from).collect()).collect();
    let mut want: BTreeMap<u64, Vec<(u64, bool)>> = BTreeMap::new();
    for l in std::fs::read_to_string(format!("{dir}/want.txt")).unwrap().lines() { let f: Vec<&str> = l.split_whitespace().collect(); want.entry(f[1].parse().unwrap()).or_default().push((f[0].parse().unwrap(), f[2] == "f")); }
    let mut c = Ctx::new("d98e2e", &["--presend-live-min-age-slots", "1000000"]);
    c.p.sr1.t_fix = None;
    let _ = std::fs::remove_file(&c.pre);
    std::fs::copy(&meta[0][0], &c.pre).unwrap();
    c.keys(&format!(r#""sr1": "log", "sr1_need": "both", "sr1_thr": {t}, "sr1_log_thr": {t}, "sr1_rec_min": {}, "sr1_model": "{}", "sr1_model_sha256": "{}""#, meta[0][4], meta[0][1], meta[0][2], t = meta[0][3]));
    c.ticks(|p| p.sr1.core.is_some(), "SEER's core did not come up");
    assert_eq!((c.p.sr1.model.as_ref().unwrap().sha256.as_str(), c.p.sr1.core.as_ref().unwrap().tables.loaded), (meta[0][2].as_str(), true));
    c.fresh();
    keys(&mut c, r#""flag_size": "log""#);
    let (big, rx) = crossbeam_channel::unbounded(); c.rtx = big; c.p.bh90.rec.rx = Some(rx);
    let mut out = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/flags98.txt")).unwrap());
    let mut la: FxHashMap<Pk, Launch> = FxHashMap::default();
    let mut toks: FxHashMap<u64, Pk> = FxHashMap::default();
    let (mut now, mut id, mut n) = (0u64, 9_800_000u64, [0u64; 3]);
    let mut open: Vec<(u64, u64, Pk)> = Vec::new();
    let sh = c.p.sh.clone();
    for part in &meta[1..] {
        let (run, lo, hi) = (part[0].clone(), part[1].parse::<u64>().unwrap(), part[2].parse::<u64>().unwrap());
        let mut list = arbx::rectap::List::default();
        for x in std::fs::read_to_string(&part[3]).unwrap().lines() { let mut f = x.split_whitespace(); list.m.insert(f.next().unwrap().parse().unwrap(), f.next().unwrap().parse().unwrap()); }
        let q = Mutex::new(arbx::tape90::files(arbx::tape90::TAPE, &run));
        let agg: Mutex<(Vec<arbx::tape90::CTx>, Vec<arbx::tape91::Row>)> = Mutex::new((Vec::new(), Vec::new()));
        std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
            let Some(f) = q.lock().unwrap().pop() else { break };
            let mut st1 = arbx::tape91::St { lo: u64::MAX, ..Default::default() };
            let r = arbx::tape91::scan(&f, &list, &mut st1);
            if st1.hi < lo || st1.lo > hi { continue; }
            let (t, _, _) = arbx::tape90::decode_file(&f).unwrap();
            let mut g = agg.lock().unwrap();
            g.0.extend(t.into_iter().filter(|t| t.slot >= lo && t.slot <= hi)); g.1.extend(r.into_iter().filter(|t| t.slot >= lo && t.slot <= hi));
        }); });
        let (mut txs, mut tr) = agg.into_inner().unwrap();
        txs.sort_by_key(|t| (t.slot, t.idx)); txs.dedup_by_key(|t| (t.slot, t.idx));
        tr.sort_by_key(|t| (t.slot, t.idx)); tr.dedup_by_key(|t| (t.slot, t.idx));
        list.made = arbx::feeds::clock::now_ns() / 1_000_000_000; list.to_slot = hi;
        c.p.rec91_list_set(Ok(list));
        // (the model's date is watched against the real clock, a list and its stream likewise)
        c.p.sr1.b.date = Some((t93::now_s(), "made")); c.p.b93_hold(true);
        // (reading a piece of the tape takes a minute of real time: the records count as silent until the next event)
        c.tries(&[0xEE; 32], 1, [0xB1; 32], arbx::rectap::Kind::Noop); c.p.rec91_drain(); c.p.fs98_state();
        // (the highest place the engine sees in our fills' slots: against the block's own number of places)
        { let mut hi: BTreeMap<u64, u32> = BTreeMap::new(); for t in &txs { if want.get(&t.slot).is_some_and(|v| v.iter().any(|w| w.1)) { let x = hi.entry(t.slot).or_default(); *x = (*x).max(t.idx as u32 + 1); } } for (s, x) in hi { writeln!(out, "0 {s} ln {x}").unwrap(); } }
        let mut k = 0usize;
        for t in &txs {
            while k < tr.len() && (tr[k].slot, tr[k].idx) < (t.slot, t.idx) {
                let r = &tr[k]; k += 1;
                let _ = c.rtx.send(arbx::feeds::RecTx { slot: r.slot, idx: r.idx as u64, t_rx: arbx::feeds::clock::now_ns(), kind: r.kind, payer: r.payer, keys: r.mints.clone() });
                if k % 256 == 0 { c.p.rec91_drain(); }
            }
            for cr in &t.creates { la.insert(cr.mint, snipe_build::launch_from_target(cr.mint, cr.creator)); }
            for r in &t.rows { toks.entry(arbx::rectap::head(&r.mint)).or_insert(r.mint); }
            let x = arbx::feeds::ExecInfo { index: t.idx as u64, fee: t.fee as u64, ok: true, mayhem: t.mayhem,
                creates: t.creates.iter().map(|c| CreateEvent { mint: c.mint, bonding_curve: la[&c.mint].bonding_curve, user: c.user, creator: c.creator }).collect(),
                trades: t.rows.iter().map(|r| TradeEvent { mint: r.mint, sol: r.sol, tok: r.tok, buy: r.buy, user: r.user, vsol: r.vsol, vtok: r.vtok, fbps: 95, cbps: 30 }).collect() };
            let mut sig = [0u8; 64]; sig[..8].copy_from_slice(&t.slot.to_be_bytes()); sig[8..16].copy_from_slice(&(t.idx as u64).to_be_bytes()); sig[16] = 0x93;
            let a = arbx::feeds::Arrival { feed: 0, slot: t.slot, t_rx: t.bt as u64 * 1_000_000_000, t_decoded: 0, executed: Some(true), tx: arbx::tx::Tx { sig, keys: vec![t.payer], ..Default::default() }, poh: None, raw: arbx::feeds::RawTx::None, exec: Some(Arc::new(x.clone())) };
            c.p.on_arrival(&a, t.slot);
            c.p.on_exec(&a, &x, t.slot, |m: &Pk| la.get(m).cloned(), &|_| false, None);
            c.recs.clear(); c.lines.clear(); c.cmds.clear();
            if t.slot <= now { c.drain(); continue; }
            // THE CLOCK ENTERED SLOT `now`: both looks at it are done; a try signed in it reads what stands here
            now = t.slot;
            assert_eq!(c.p.bh90.fs98.state, S_OK, "slot {now}: {:?}", c.p.bh90.fs98.said);
            for (id, l, m) in open.iter().filter(|o| o.1 == now) {
                let j = sh.f47.fs98.judge(*id, 1, *l, false, 490_000_000, |_| true).unwrap();
                writeln!(out, "{} {l} f {} {} {} {} {} {}", arbx::rectap::head(m), j.f.cls.s(), j.f.st, j.f.score, j.f.str_, j.want, j.one_at).unwrap(); n[0] += 1;
            }
            for (id, _, _) in open.iter().filter(|o| o.1 <= now) { c.p.fs98_end(*id); sh.f47.fs98.free(*id); }
            open.retain(|o| o.1 > now);
            c.p.bh90.fs98.ended.clear();
            for (h, f) in want.get(&now).into_iter().flatten().filter(|w| !w.1) {
                let _ = f;
                let g = toks.get(h).and_then(|m| c.p.fs98_of(m, now));
                match g { Some(g) => writeln!(out, "{h} {now} t {} {} {} {}", g.cls.s(), g.st, g.score, g.str_).unwrap(), None => writeln!(out, "{h} {now} t unseen 0 NaN NaN").unwrap() }; n[1] += 1;
            }
            // our tries' windows, armed two slots before (a real T2 window: the slot after its trigger)
            for l in [now + 1, now + 2] { for (h, _) in want.get(&l).into_iter().flatten().filter(|w| w.1) {
                let Some(m) = toks.get(h).copied() else { n[2] += (l == now + 1) as u64; continue };
                if open.iter().any(|o| o.1 == l && o.2 == m) { continue; }
                id += 1; c.p.fs98_reg(id, false, m); open.push((id, l, m));
            } }
            c.drain();
        }
        eprintln!("dip98 flags: {run} {lo}..{hi}: {} pump txs, {} listed tries; so far {} of our tries, {} table rows, {} tokens not seen", txs.len(), tr.len(), n[0], n[1], n[2]);
    }
    let (p50, p99) = c.p.bh90.fs98.us.pct();
    eprintln!("dip98 flags: the main loop's work per slot with open windows p50 {p50:.1} p99 {p99:.1} us");
}
