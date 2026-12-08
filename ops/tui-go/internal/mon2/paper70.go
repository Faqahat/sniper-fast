package mon2

// dip70 PAPER: the engine's new paper per arm (engine ps70_paper.rs, the lib paper*.rs; the records:
// sniper-dip70/ops/paper/PAPER_RECORDS.md). paper_model (the landing model in use; a refused file), paper_window (one window's
// paper when it settled: f, e_net, cond_net, sigma in lamports, or "unsupported" and why), paper_pair (a live window's final
// live outcome next to its paper), paper_status (every 60 s: THE COMMON PER-ARM SHAPE, read as it comes, no code per arm: an
// arm kind this monitor has never heard of still gets its row), paper_drift (a live arm left the owner's bar / came back) and
// run_end.dip70_paper. Paper never changes a decision and never a NET number: these records feed P70Acc only (v1's core
// has no reader for them: they are counted as unknown records, nothing else; tests: NET with and without them).

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"strings"
)

// P70B: a yes / no of the owner's bar that the engine may leave out (null: not judged yet).
type P70B int8

const (
	P70Wait P70B = 0  // null / absent: not judged
	P70OK   P70B = 1  // inside
	P70Fail P70B = -1 // outside
)

// P70Bar: a live arm's owner's bar over the run (its paper_status entry's "bar", a paper_drift's): TOTAL within
// max(0.15 SOL, 20 %) or 2 sigma; same sign and fill agreement >= the model's ideal - 5 points; fill rate +-15 %.
type P70Bar struct {
	N          int64   `json:"n"`
	Total      P70B    `json:"total_ok"`
	Sign       P70B    `json:"sign_ok"`
	Agree      P70B    `json:"agree_ok"`
	Rate       P70B    `json:"rate_ok"`
	Owner      P70B    `json:"owner_ok"`
	Z          float64 `json:"z"`
	HasZ       bool    `json:"has_z"`
	SameSign   float64 `json:"same_sign"`
	SignIdeal  float64 `json:"sign_ideal"`
	AgreeC     float64 `json:"agree"`
	AgreeIdeal float64 `json:"agree_ideal"`
	RateRel    float64 `json:"rate_rel"`
	HasSame    bool    `json:"has_same_sign"`
	HasSignI   bool    `json:"has_sign_ideal"`
	HasAgree   bool    `json:"has_agree"`
	HasAgreeI  bool    `json:"has_agree_ideal"`
	HasRate    bool    `json:"has_rate_rel"`
	// the engine's Bar struct's own SOL figures when the record has them (else the arm's totals stand in)
	Live, Paper, Diff, Tol, Sigma            float64
	HasLive, HasPaper, HasDiff, HasTol, HasS bool
}

// P70Arm: one arm of a paper_status (the common shape).
type P70Arm struct {
	Name       string  `json:"name"`
	Kind       string  `json:"kind"`
	Mode       string  `json:"mode"` // live | log | dry
	Windows    int64   `json:"windows"`
	Would      float64 `json:"would_fills"` // sum of f over the log windows
	Fills      int64   `json:"fills"`       // live fills
	PFills     float64 `json:"paper_fills"` // sum of f over the live windows
	Paper      float64 `json:"paper_sol"`   // sum of e_net (SOL)
	Sigma      float64 `json:"sigma_sol"`
	Live       float64 `json:"live_sol"` // sum of the paired windows' live net (SOL; a log arm: none)
	Blocked    int64   `json:"blocked"`
	Saved      float64 `json:"saved_sol"`
	HasWould   bool    `json:"has_would"`
	HasFills   bool    `json:"has_fills"`
	HasPFills  bool    `json:"has_paper_fills"`
	HasPaper   bool    `json:"has_paper"`
	HasSigma   bool    `json:"has_sigma"`
	HasLive    bool    `json:"has_live"`
	HasBlocked bool    `json:"has_blocked"`
	HasSaved   bool    `json:"has_saved"`
	Trust      string  `json:"trust"` // ok | drift | rough | borrowed | unsupported
	Landing    string  `json:"landing,omitempty"`
	Why        string  `json:"why,omitempty"`
	Bar        *P70Bar `json:"bar,omitempty"`
	Drift      bool    `json:"drift"`
}

// Unsupported: the arm has no paper number (only its why).
func (a *P70Arm) Unsupported() bool { return a.Trust == "unsupported" }

// P70Status: one paper_status (or run_end.dip70_paper).
type P70Status struct {
	T       int64    `json:"t"`
	Sess    int      `json:"sess"`
	Model   string   `json:"model"`
	Sha     string   `json:"sha"`
	Queue   int64    `json:"queue"`
	Dropped int64    `json:"dropped"`
	Arms    []P70Arm `json:"arms"`
}

// P70Model: one paper_model record.
type P70Model struct {
	T       int64
	OK      bool
	Path    string
	Version string
	Sha     string // sha256 as written
	FitRuns []string
	Kinds   []string
	Cells   int64
	Err     string
	InUse   string
}

// P70Drift: a paper_drift record.
type P70Drift struct {
	T     int64   `json:"t"`
	Sess  int     `json:"sess"`
	Kind  string  `json:"kind"`
	Name  string  `json:"name"`
	Scope string  `json:"scope"`
	Alarm bool    `json:"alarm"`
	N     int64   `json:"n"`
	Fills int64   `json:"fills"`
	Live  float64 `json:"live_sol"`
	Paper float64 `json:"paper_sol"`
	Diff  float64 `json:"diff_sol"`
	Sigma float64 `json:"sigma_sol"`
	Z     float64 `json:"z"`
	HasZ  bool    `json:"has_z"`
}

// P70WinRec: one settled window (the ARMS tab's recent paper).
type P70WinRec struct {
	T       int64
	Mint    string
	Mode    string
	F       float64
	ENet    float64 // SOL
	Cond    float64 // SOL
	HasCond bool
	Weight  float64
	Unsup   bool
	Why     string
}

// P70Wins: an arm's paper_window records over the journal (counts, sums for the counted fallback, the newest 8).
type P70Wins struct {
	Name   string
	Mode   string // the newest window's
	N      int64
	Unsup  int64
	Why    string // the newest unsupported window's why
	LiveF  float64
	LogF   float64
	ENet   float64 // SOL (log windows: x their caps weight)
	Sig2   float64 // sum of sigma^2 (SOL^2)
	T0, T1 int64
	Last   []P70WinRec
}

// P70Pair: a live window's paper next to its final live outcome (paper_pair).
type P70Pair struct {
	F      float64
	ENet   float64 // SOL
	Cond   float64 // SOL
	HasC   bool
	Sigma  float64 // SOL
	Filled bool
	Net    int64 // live net (lamports): realized + rent back - the failed tries' fees
}

// P70PairSum: an arm's pairs.
type P70PairSum struct {
	N, Filled int64
	Live      int64 // lamports
	Paper     float64
}

// P70Acc: dip70's paper records (nil in Acc: none).
type P70Acc struct {
	N          int64
	Sess       int // the session of Status / Series
	Model      P70Model
	HasModel   bool
	ModelOK    P70Model // the newest accepted model
	HasModelOK bool
	Status     *P70Status
	StatusN    int64
	SessT0     int64           // the current session's start (its run_start)
	Series     map[string][]Pt // kind -> paper_sol at each status of this session
	Drift      map[string]*P70Drift
	Alarms     map[string]int64 // kind -> alarms raised (paper_drift on) over the journal
	Wins       map[string]*P70Wins
	Order      []string            // kinds in the order their windows / statuses came
	Pairs      map[string]*P70Pair // "sess|w|mint"
	PairSum    map[string]*P70PairSum
	Windows    int64 // paper_window records
	End        *P70Status
	EndWindows int64
	EndSettled int64
}

func newP70Acc() *P70Acc {
	return &P70Acc{Series: map[string][]Pt{}, Drift: map[string]*P70Drift{}, Alarms: map[string]int64{}, Wins: map[string]*P70Wins{},
		Pairs: map[string]*P70Pair{}, PairSum: map[string]*P70PairSum{}}
}

func (A *Acc) p70() *P70Acc {
	if A.P70 == nil {
		A.P70 = newP70Acc()
		A.P70.Sess, A.P70.SessT0 = A.Sess, A.RunT
	}
	return A.P70
}

func (P *P70Acc) see(kind string) {
	for _, k := range P.Order {
		if k == kind {
			return
		}
	}
	P.Order = append(P.Order, kind)
}

// ------------------------------------------------------------------------------------------------ tolerant JSON

var jNull = []byte("null")

func rawIsNull(r json.RawMessage) bool { return len(r) == 0 || bytes.Equal(bytes.TrimSpace(r), jNull) }

// rawF: the first of keys that holds a number.
func rawF(m map[string]json.RawMessage, keys ...string) (float64, bool) {
	for _, k := range keys {
		r := m[k]
		if rawIsNull(r) {
			continue
		}
		var x float64
		if json.Unmarshal(r, &x) == nil && !math.IsNaN(x) && !math.IsInf(x, 0) {
			return x, true
		}
	}
	return 0, false
}

// rawBool: the first of keys that holds true / false (P70Wait: none of them does).
func rawBool(m map[string]json.RawMessage, keys ...string) P70B {
	for _, k := range keys {
		r := m[k]
		if rawIsNull(r) {
			continue
		}
		var b bool
		if json.Unmarshal(r, &b) == nil {
			if b {
				return P70OK
			}
			return P70Fail
		}
	}
	return P70Wait
}

func rawS(m map[string]json.RawMessage, keys ...string) string {
	for _, k := range keys {
		r := m[k]
		if rawIsNull(r) {
			continue
		}
		var s string
		if json.Unmarshal(r, &s) == nil {
			return s
		}
	}
	return ""
}

func rawObj(r json.RawMessage) map[string]json.RawMessage {
	if rawIsNull(r) {
		return nil
	}
	var m map[string]json.RawMessage
	if json.Unmarshal(r, &m) != nil {
		return nil
	}
	return m
}

// p70Bar: a bar object (the status's keys; the engine's Bar struct names as a fallback).
func p70Bar(r json.RawMessage) *P70Bar {
	m := rawObj(r)
	if m == nil {
		return nil
	}
	b := &P70Bar{}
	if n, ok := rawF(m, "n"); ok {
		b.N = int64(n)
	}
	b.Total = rawBool(m, "total_ok", "owner_total")
	b.Sign = rawBool(m, "sign_ok", "sign2")
	b.Agree = rawBool(m, "agree_ok", "agree2")
	b.Rate = rawBool(m, "rate_ok", "rate")
	b.Owner = rawBool(m, "owner_ok")
	b.Z, b.HasZ = rawF(m, "z")
	b.SameSign, b.HasSame = rawF(m, "same_sign")
	b.SignIdeal, b.HasSignI = rawF(m, "sign_ideal", "sign_impl")
	b.AgreeC, b.HasAgree = rawF(m, "agree", "agree_c")
	b.AgreeIdeal, b.HasAgreeI = rawF(m, "agree_ideal", "agree_impl")
	b.RateRel, b.HasRate = rawF(m, "rate_rel")
	b.Live, b.HasLive = rawF(m, "live", "live_sol")
	b.Paper, b.HasPaper = rawF(m, "paper", "paper_sol")
	b.Diff, b.HasDiff = rawF(m, "diff", "diff_sol")
	b.Tol, b.HasTol = rawF(m, "tol")
	b.Sigma, b.HasS = rawF(m, "sigma", "sigma_sol")
	return b
}

// p70Arm: one entry of a status's "arms".
func p70Arm(m map[string]json.RawMessage) P70Arm {
	a := P70Arm{Name: rawS(m, "name"), Kind: strings.ToLower(rawS(m, "kind", "arm")), Mode: strings.ToLower(rawS(m, "mode")), Trust: strings.ToLower(rawS(m, "trust")),
		Landing: rawS(m, "landing"), Why: rawS(m, "why")}
	if a.Kind == "" {
		a.Kind = strings.ToLower(a.Name)
	}
	if a.Name == "" {
		a.Name = armName(a.Kind)
	}
	if strings.ToLower(rawS(m, "paper")) == "unsupported" {
		a.Trust = "unsupported"
	}
	if n, ok := rawF(m, "windows"); ok {
		a.Windows = int64(n)
	}
	a.Would, a.HasWould = rawF(m, "would_fills")
	if n, ok := rawF(m, "fills"); ok {
		a.Fills, a.HasFills = int64(n), true
	}
	a.PFills, a.HasPFills = rawF(m, "paper_fills")
	a.Paper, a.HasPaper = rawF(m, "paper_sol")
	a.Sigma, a.HasSigma = rawF(m, "sigma_sol")
	a.Live, a.HasLive = rawF(m, "live_sol")
	if n, ok := rawF(m, "blocked"); ok {
		a.Blocked, a.HasBlocked = int64(n), true
	}
	a.Saved, a.HasSaved = rawF(m, "saved_sol")
	a.Bar = p70Bar(m["bar"])
	a.Drift = rawBool(m, "drift") == P70OK
	if a.Unsupported() { // no number is ever shown for such an arm
		a.HasPaper, a.HasSigma, a.HasLive, a.HasWould, a.HasPFills, a.HasSaved = false, false, false, false, false, false
	}
	return a
}

// p70Status: a paper_status (or run_end's dip70_paper object).
func p70Status(m map[string]json.RawMessage) *P70Status {
	s := &P70Status{Model: rawS(m, "model"), Sha: rawS(m, "sha")}
	if t, ok := rawF(m, "t"); ok {
		s.T = int64(t)
	}
	if n, ok := rawF(m, "queue"); ok {
		s.Queue = int64(n)
	}
	if n, ok := rawF(m, "dropped"); ok {
		s.Dropped = int64(n)
	}
	var arms []map[string]json.RawMessage
	if json.Unmarshal(m["arms"], &arms) == nil {
		for _, x := range arms {
			if x != nil {
				s.Arms = append(s.Arms, p70Arm(x))
			}
		}
	}
	return s
}

// tInt: a record's "t" (it is an integer in the engine's records; a float is read too).
func tInt(m map[string]json.RawMessage) int64 {
	var t int64
	if r := m["t"]; !rawIsNull(r) && json.Unmarshal(r, &t) == nil {
		return t
	}
	f, _ := rawF(m, "t")
	return int64(f)
}

// ------------------------------------------------------------------------------------------------ the feed

// p70Feed: the paper records (true = consumed); run_end is looked at and left to the others.
func (A *Acc) p70Feed(e string, line []byte) bool {
	switch e {
	case "paper_model", "paper_window", "paper_pair", "paper_status", "paper_drift":
	case "run_end":
		if bytes.Contains(line, []byte(`"dip70_paper"`)) {
			A.p70End(line)
		}
		return false
	default:
		return false
	}
	var m map[string]json.RawMessage
	if json.Unmarshal(line, &m) != nil {
		return true
	}
	P := A.p70()
	P.N++
	t := tInt(m)
	A.seeT(t)
	switch e {
	case "paper_model":
		md := P70Model{T: t, OK: rawBool(m, "ok") != P70Fail, Path: rawS(m, "path"), Version: rawS(m, "version"), Sha: rawS(m, "sha256", "sha"),
			Err: rawS(m, "err"), InUse: rawS(m, "in_use")}
		json.Unmarshal(m["fit_runs"], &md.FitRuns)
		json.Unmarshal(m["kinds"], &md.Kinds)
		if n, ok := rawF(m, "cells"); ok {
			md.Cells = int64(n)
		}
		P.Model, P.HasModel = md, true
		if md.OK {
			P.ModelOK, P.HasModelOK = md, true
		}
	case "paper_window":
		P.Windows++
		k := strings.ToLower(rawS(m, "arm", "kind"))
		if k == "" {
			return true
		}
		P.see(k)
		W := P.Wins[k]
		if W == nil {
			W = &P70Wins{}
			P.Wins[k] = W
		}
		if n := rawS(m, "name"); n != "" {
			W.Name = n
		}
		r := P70WinRec{T: t, Mint: rawS(m, "mint"), Mode: strings.ToLower(rawS(m, "mode")), Weight: 1}
		W.Mode = r.Mode
		W.N++
		if W.T0 == 0 || (t > 0 && t < W.T0) {
			W.T0 = t
		}
		W.T1 = max(W.T1, t)
		if strings.ToLower(rawS(m, "paper")) == "unsupported" {
			r.Unsup, r.Why = true, rawS(m, "why")
			W.Unsup++
			W.Why = r.Why
		} else {
			if c := rawObj(m["caps"]); c != nil {
				if w, ok := rawF(c, "weight"); ok {
					r.Weight = w
				}
				r.Why = rawS(c, "why")
			}
			r.F, _ = rawF(m, "f")
			en, _ := rawF(m, "e_net")
			r.ENet = en / 1e9
			if c, ok := rawF(m, "cond_net"); ok {
				r.Cond, r.HasCond = c/1e9, true
			}
			sg, _ := rawF(m, "sigma")
			if r.Mode == "live" {
				W.LiveF += r.F
				W.ENet += r.ENet
				W.Sig2 += (sg / 1e9) * (sg / 1e9)
			} else { // a log arm's would-window: its caps' weight (the share of the paper's paths the arm was free)
				W.LogF += r.F * r.Weight
				W.ENet += r.ENet * r.Weight
				W.Sig2 += (sg / 1e9 * r.Weight) * (sg / 1e9 * r.Weight)
			}
		}
		W.Last = append(W.Last, r)
		if len(W.Last) > 8 {
			W.Last = W.Last[len(W.Last)-8:]
		}
	case "paper_pair":
		k := strings.ToLower(rawS(m, "arm", "kind"))
		var w int64
		if x, ok := rawF(m, "w"); ok {
			w = int64(x)
		}
		lv, pp := rawObj(m["live"]), rawObj(m["paper"])
		p := &P70Pair{Filled: rawBool(lv, "filled") == P70OK}
		if n, ok := rawF(lv, "net"); ok {
			p.Net = int64(math.Round(n))
		}
		p.F, _ = rawF(pp, "f")
		en, _ := rawF(pp, "e_net")
		p.ENet = en / 1e9
		if c, ok := rawF(pp, "cond_net"); ok {
			p.Cond, p.HasC = c/1e9, true
		}
		sg, _ := rawF(pp, "sigma")
		p.Sigma = sg / 1e9
		P.Pairs[sk(A.Sess, w, rawS(m, "mint"))] = p
		if k != "" {
			P.see(k)
			s := P.PairSum[k]
			if s == nil {
				s = &P70PairSum{}
				P.PairSum[k] = s
			}
			s.N++
			if p.Filled {
				s.Filled++
			}
			s.Live += p.Net
			s.Paper += p.ENet
		}
	case "paper_status":
		s := p70Status(m)
		s.T, s.Sess = t, A.Sess
		if P.Sess != A.Sess || P.Status == nil {
			P.Series = map[string][]Pt{}
		}
		P.Sess, P.SessT0 = A.Sess, A.RunT
		P.Status = s
		P.StatusN++
		for _, a := range s.Arms {
			P.see(a.Kind)
			if a.HasPaper {
				pts := append(P.Series[a.Kind], Pt{t, a.Paper})
				if len(pts) > 2000 { // every other point (the last stays exact)
					k := 0
					for i := 0; i < len(pts); i += 2 {
						pts[k] = pts[i]
						k++
					}
					pts = pts[:k]
					if pts[len(pts)-1].T != t {
						pts = append(pts, Pt{t, a.Paper})
					}
				}
				P.Series[a.Kind] = pts
			}
		}
	case "paper_drift":
		d := &P70Drift{T: t, Sess: A.Sess, Kind: strings.ToLower(rawS(m, "arm", "kind")), Name: rawS(m, "name"), Scope: rawS(m, "scope"),
			Alarm: rawBool(m, "alarm") == P70OK}
		if n, ok := rawF(m, "n"); ok {
			d.N = int64(n)
		}
		if n, ok := rawF(m, "fills"); ok {
			d.Fills = int64(n)
		}
		d.Live, _ = rawF(m, "live_sol")
		d.Paper, _ = rawF(m, "paper_sol")
		d.Diff, _ = rawF(m, "diff_sol")
		d.Sigma, _ = rawF(m, "sigma_sol")
		d.Z, d.HasZ = rawF(m, "z")
		if d.Kind == "" {
			d.Kind = strings.ToLower(d.Name)
		}
		P.see(d.Kind)
		P.Drift[d.Kind] = d
		if d.Alarm {
			P.Alarms[d.Kind]++
		}
	}
	return true
}

// p70End: run_end.dip70_paper (the paper_status shape at the run's end, + windows / settled / dropped).
func (A *Acc) p70End(line []byte) {
	var o struct {
		T int64                      `json:"t"`
		P map[string]json.RawMessage `json:"dip70_paper"`
	}
	if json.Unmarshal(line, &o) != nil || o.P == nil {
		return
	}
	P := A.p70()
	P.N++
	s := p70Status(o.P)
	s.T, s.Sess = o.T, A.Sess
	P.End = s
	if n, ok := rawF(o.P, "windows"); ok {
		P.EndWindows = int64(n)
	}
	if n, ok := rawF(o.P, "settled"); ok {
		P.EndSettled = int64(n)
	}
	for _, a := range s.Arms {
		P.see(a.Kind)
	}
}

// Pair: the paper_pair of a live window (nil = none).
func (P *P70Acc) Pair(sess int, w int64, mint string) *P70Pair {
	if P == nil {
		return nil
	}
	return P.Pairs[sk(sess, w, mint)]
}

// ------------------------------------------------------------------------------------------------ the board

// Paper70: the dip70 paper on the board (nil: the run has none of its records).
type Paper70 struct {
	Model       string   `json:"model"`          // the version in use
	Sha         string   `json:"sha"`            // its sha256, the first 12
	Path        string   `json:"path,omitempty"` // the model file
	FitRuns     []string `json:"fit_runs,omitempty"`
	Cells       int64    `json:"cells,omitempty"`
	HasStatus   bool     `json:"has_status"`
	T           int64    `json:"t"` // the newest status
	Queue       int64    `json:"queue"`
	Dropped     int64    `json:"dropped"`
	Stale       bool     `json:"stale,omitempty"` // the newest status is an earlier session's (none since the restart)
	End         bool     `json:"end,omitempty"`   // the numbers are run_end's
	Refused     string   `json:"refused,omitempty"`
	RefusedPath string   `json:"refused_path,omitempty"`
	InUse       string   `json:"in_use,omitempty"`
	Drift       []string `json:"drift,omitempty"` // the live arms with the drift alarm on
	Windows     int64    `json:"windows"`
	Arms        int      `json:"arms"`
}

// P70View: an arm's new paper on the ARMS tab.
type P70View struct {
	P70Arm
	Counted  bool      `json:"counted,omitempty"`   // no status yet: counted from its windows
	DriftOn  bool      `json:"drift_on"`            // the alarm now (the newest of the status and paper_drift)
	DriftRec *P70Drift `json:"drift_rec,omitempty"` // its newest paper_drift
	Alarms   int64     `json:"alarms,omitempty"`
	Pts      []Pt      `json:"pts,omitempty"` // paper_sol at each status of this session
	PerH     float64   `json:"per_h"`
	Recent   []Recent  `json:"recent,omitempty"` // its newest windows (never an unsupported one)
	Pairs    int64     `json:"pairs,omitempty"`
	Only     bool      `json:"only,omitempty"` // the row exists only from the paper records (an arm with no monitor code / records)
	Model    string    `json:"model"`
	Stale    bool      `json:"stale,omitempty"`
}

func sha12(s string) string {
	if len(s) > 12 {
		return s[:12]
	}
	return s
}

// p70Cur: the status the board shows (run_end's when it is newer).
func (P *P70Acc) cur() *P70Status {
	s := P.Status
	if P.End != nil && (s == nil || P.End.T >= s.T) {
		s = P.End
	}
	return s
}

// paper70: the board's paper cell / NEEDS YOU inputs.
func (b *Board) paper70(A *Acc) {
	P := A.P70
	if P == nil || P.N == 0 {
		return
	}
	x := &Paper70{Windows: P.Windows}
	if P.HasModelOK {
		x.Model, x.Sha, x.Path, x.FitRuns, x.Cells = P.ModelOK.Version, sha12(P.ModelOK.Sha), P.ModelOK.Path, P.ModelOK.FitRuns, P.ModelOK.Cells
	}
	if s := P.cur(); s != nil {
		x.HasStatus, x.T, x.Queue, x.Dropped, x.Arms = true, s.T, s.Queue, s.Dropped, len(s.Arms)
		x.End = s == P.End
		x.Stale = s.Sess != A.Sess
		if s.Model != "" {
			x.Model = s.Model
		}
		if s.Sha != "" {
			x.Sha = sha12(s.Sha)
		}
	}
	if P.HasModel && !P.Model.OK {
		x.Refused, x.RefusedPath, x.InUse = P.Model.Err, P.Model.Path, P.Model.InUse
		if x.Refused == "" {
			x.Refused = "refused"
		}
	}
	if !x.Stale {
		for _, k := range P.Order {
			if v := b.p70View(k, A); v != nil && v.Mode == "live" && v.DriftOn {
				x.Drift = append(x.Drift, v.Name)
			}
		}
	}
	b.P70 = x
}

// p70View: arm k's new paper (nil: none of its records).
func (b *Board) p70View(k string, A *Acc) *P70View {
	P := A.P70
	if P == nil {
		return nil
	}
	v := &P70View{}
	s := P.cur()
	found := false
	if s != nil {
		for _, a := range s.Arms {
			if a.Kind == k {
				v.P70Arm, found = a, true
				break
			}
		}
		v.Model, v.Stale = s.Model, s.Sess != A.Sess
	}
	W := P.Wins[k]
	if !found {
		if W == nil || W.N == 0 { // no status entry, no window: no paper for this arm
			return nil
		}
		// no status yet (its first comes 60 s after the start): counted from its windows and pairs
		v.Counted = true
		v.Name, v.Kind, v.Mode, v.Windows = W.Name, k, W.Mode, W.N
		if v.Name == "" {
			v.Name = armName(k)
		}
		if W.Unsup == W.N {
			v.Trust, v.Why = "unsupported", W.Why
		} else {
			v.Paper, v.HasPaper = W.ENet, true
			v.Sigma, v.HasSigma = math.Sqrt(W.Sig2), true
			if v.Mode == "live" {
				v.PFills, v.HasPFills = W.LiveF, true
			} else {
				v.Would, v.HasWould = W.LogF, true
			}
			if ps := P.PairSum[k]; ps != nil {
				v.Live, v.HasLive = float64(ps.Live)/lamF, true
				v.Fills, v.HasFills = ps.Filled, true
			}
		}
		if P.HasModelOK {
			v.Model = P.ModelOK.Version
		}
	}
	// the drift alarm now: the newest of the status entry's flag and the arm's paper_drift record
	v.DriftOn = v.Drift
	if d := P.Drift[k]; d != nil {
		v.DriftRec = d
		if s == nil || !found || d.T > s.T {
			v.DriftOn = d.Alarm
		}
	}
	v.Alarms = P.Alarms[k]
	if ps := P.PairSum[k]; ps != nil {
		v.Pairs = ps.N
	}
	if !v.Unsupported() {
		v.Pts = append([]Pt(nil), P.Series[k]...)
		if s != nil && found && s.T > P.SessT0 && P.SessT0 > 0 {
			if h := float64(s.T-P.SessT0) / 3600e9; h > 0.05 {
				v.PerH = v.Paper / h
			}
		}
		if W != nil {
			for i := len(W.Last) - 1; i >= 0; i-- {
				r := W.Last[i]
				if r.Unsup {
					continue
				}
				why := fmt.Sprintf("f %.2f", r.F)
				if r.HasCond {
					why += " · if filled " + fmtS(r.Cond, 4)
				}
				if r.Weight < 1 {
					why += fmt.Sprintf(" · x%.2f", r.Weight)
					if r.Why != "" {
						why += " " + strings.ReplaceAll(r.Why, "_", " ")
					}
				}
				v.Recent = append(v.Recent, Recent{T: r.T, Mint: r.Mint, Sol: r.ENet, Why: why})
			}
		}
	}
	return v
}

func fmtS(x float64, d int) string {
	return fmt.Sprintf("%+.*f", d, x)
}

// p70Rows: the arms that have new paper and no row of their own (a kind this monitor has no code for, or no other record
// of theirs in the run), from the common shape alone, in the order the engine lists them.
func (b *Board) p70Rows(A *Acc, have map[string]bool) []ArmView {
	P := A.P70
	if P == nil {
		return nil
	}
	var out []ArmView
	for _, k := range P.Order {
		if have[k] {
			continue
		}
		v := b.p70View(k, A)
		if v == nil {
			continue
		}
		v.Only = true
		mode := normMode(v.Mode)
		name := v.Name
		if armKnown(k) { // a kind this monitor knows: its name here (the engine's dip70 "GD" is GD-R, dip71's "LEADCOPY" LC1)
			name = armName(k)
		}
		av := ArmView{ArmRow: ArmRow{Key: k, Name: name, Desc: armDesc[k], Type: ArmType(k), Mode: mode}, Line: armLines[k]}
		if av.Line == "" {
			av.Line = "an arm this monitor has no code for: its row is the engine's paper status (" + k + ")"
		}
		if v.HasWould {
			av.Count = fmt.Sprintf("%.1f would", v.Would)
		}
		av.P70 = v
		if W := P.Wins[k]; W != nil && W.T0 > 0 {
			av.Since = W.T0
		}
		if av.Since == 0 && P.SessT0 > 0 {
			av.Since = P.SessT0
		}
		have[k] = true
		out = append(out, av)
	}
	return out
}

// p70Line: the OTHER tab's PAPER line (the model, the status's queue / dropped, the windows).
func p70Line(x *Paper70) SideLine {
	l := SideLine{Name: "PAPER"}
	var parts []string
	m := "model " + x.Model
	if x.Model == "" {
		m = "model ?"
	}
	if x.Sha != "" {
		m += " (" + x.Sha + ")"
	}
	parts = append(parts, m)
	if n := len(x.FitRuns); n > 0 {
		parts = append(parts, fmt.Sprintf("fit on %d runs %s..%s", n, x.FitRuns[0], x.FitRuns[n-1]))
	}
	parts = append(parts, fmt.Sprintf("%d windows", x.Windows))
	if x.HasStatus {
		parts = append(parts, fmt.Sprintf("%d arms · queue %d · dropped %d", x.Arms, x.Queue, x.Dropped))
	} else {
		parts = append(parts, "no status yet")
	}
	if x.Stale {
		parts = append(parts, "status from before the restart")
	}
	if x.Refused != "" {
		parts = append(parts, "a new model REFUSED: "+x.Refused)
	}
	if x.Dropped > 0 || x.Refused != "" || x.Stale {
		l.Sev = "warn"
	}
	l.Text = strings.Join(parts, " · ")
	return l
}

// p70Less: the order of the non-live arms on a run with the new paper: its paper SOL (supported, high first), then the
// unsupported, then the arms without it.
func p70Less(a, c ArmView) (bool, bool) {
	rank := func(x ArmView) int {
		switch {
		case x.P70 == nil:
			return 2
		case x.P70.Unsupported() || !x.P70.HasPaper:
			return 1
		}
		return 0
	}
	ra, rc := rank(a), rank(c)
	if ra != rc {
		return ra < rc, true
	}
	if ra == 0 && a.P70.Paper != c.P70.Paper {
		return a.P70.Paper > c.P70.Paper, true
	}
	return false, false
}
