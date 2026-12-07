// Package mon2 is dipmon v2's data side: a lean, faster load of a run (records no v2 screen reads are dropped before
// any JSON parsing, the bulky analysis arrays of the tries' landing records are cut, the dipmon v1 sections v2 never
// shows are left unfed), v2's own small accumulator (fills, tape, flow, LR1, preloads), the screens' data (board.go),
// the state checkpoint (checkpoint.go) and the run list's summary cache (runs.go).
//
// The run P&L, the trades, the Filters table, the arm kinds, the lanes and the log are computed by the same core code
// as dipmon v1 (internal/core), so the numbers are v1's to the lamport (tests: the NET parity on r124 / r125 / r126).
package mon2

import (
	"bytes"

	"dipmon/internal/core"
)

// dropEv: record types no v2 screen reads and no accumulator v2 shows consumes: dropped before parsing (the bytes are
// still read). Measured on r124 (1.2 GB): react_watch alone is 253k records / 215 MB.
var dropEv = map[string]bool{
	"react_watch":                    true, // dip43 shadows (not shown)
	"presend_wide_disarm":            true, // the wide shadow (ADDED WINDOWS: not shown)
	"presend_wide_fill":              true,
	"presend_wide_exit":              true,
	"presend_live_widedumper":        true, // ADDED WINDOWS (added.go only)
	"presend_live_qf2":               true,
	"presend_live_widedumper_config": true,
	"presend_live_fam2_config":       true,
	"q1_config":                      true,
	"q1_trigger":                     true,
	"q1_outcome":                     true,
	"presend_live_tbal_snap":         true, // dip43 true balances (d43.go only)
	"presend_live_fleet":             true, // no consumer
	"lr1_trigger":                    true, // no consumer (LR1 reads lr1_decision / lr1_paper)
	"presend_live_funder":            true, // the FUNDER CLUSTERS panel (v5.go only)
}

// leanMask: the dipmon v1 accumulators a record skips (their sections are not on any v2 screen).
func leanMask(ev []byte) uint8 {
	m := core.LeanNoSkips | core.LeanNoAdd | core.LeanNoD43
	if string(ev) == "presend_attempt_land" {
		m |= core.LeanNoV5 // the LANDING BY LEADER CLIENT panel only
	}
	return m
}

var evKey = []byte(`"ev":"`)

// EvOf: a record line's "ev" (nil when none), the way core.FeedJSONL finds it.
func EvOf(line []byte) []byte {
	i := bytes.Index(line, evKey)
	if i < 0 {
		return nil
	}
	rest := line[i+6:]
	j := bytes.IndexByte(rest, '"')
	if j < 0 {
		return nil
	}
	return rest[:j]
}

// cutKeys: the tries' landing records carry the traders around the try ("after", "between": up to ~1 KB); no reader
// uses them (grep: core reads n_between, never the arrays). The rest of the line is left byte for byte.
var cutKeys = map[string][][]byte{
	"presend_attempt_land": {[]byte(`"after":`), []byte(`"between":`)},
}

// Reduce returns the line v2 feeds (the same slice when nothing is cut).
func Reduce(ev, line []byte) []byte {
	keys := cutKeys[string(ev)]
	if keys == nil {
		return line
	}
	for _, k := range keys {
		line = cutTopKey(line, k)
	}
	return line
}

// cutTopKey removes `"key":value` (and one adjacent comma) when key sits at the top level of the object; the line is
// returned unchanged when it is not there or the value cannot be delimited.
func cutTopKey(line, key []byte) []byte {
	off := 0
	for {
		i := bytes.Index(line[off:], key)
		if i < 0 {
			return line
		}
		i += off
		if depthAt(line, i) != 1 {
			off = i + len(key)
			continue
		}
		vs := i + len(key)
		ve := valueEnd(line, vs)
		if ve < 0 {
			return line
		}
		// remove the key, its value and the comma after it (or before it when it is the last key)
		s, e := i, ve
		if e < len(line) && line[e] == ',' {
			e++
		} else if s > 0 && line[s-1] == ',' {
			s--
		}
		out := make([]byte, 0, len(line)-(e-s))
		out = append(out, line[:s]...)
		out = append(out, line[e:]...)
		return out
	}
}

// depthAt: the object / array depth at byte i (strings skipped).
func depthAt(b []byte, i int) int {
	d := 0
	in := false
	for j := 0; j < i && j < len(b); j++ {
		c := b[j]
		if in {
			if c == '\\' {
				j++
			} else if c == '"' {
				in = false
			}
			continue
		}
		switch c {
		case '"':
			in = true
		case '{', '[':
			d++
		case '}', ']':
			d--
		}
	}
	return d
}

// valueEnd: the index just past the JSON value starting at i (-1 = cannot tell).
func valueEnd(b []byte, i int) int {
	for i < len(b) && (b[i] == ' ' || b[i] == '\t') {
		i++
	}
	if i >= len(b) {
		return -1
	}
	switch b[i] {
	case '{', '[':
		d := 0
		in := false
		for j := i; j < len(b); j++ {
			c := b[j]
			if in {
				if c == '\\' {
					j++
				} else if c == '"' {
					in = false
				}
				continue
			}
			switch c {
			case '"':
				in = true
			case '{', '[':
				d++
			case '}', ']':
				d--
				if d == 0 {
					return j + 1
				}
			}
		}
		return -1
	case '"':
		for j := i + 1; j < len(b); j++ {
			if b[j] == '\\' {
				j++
			} else if b[j] == '"' {
				return j + 1
			}
		}
		return -1
	default:
		for j := i; j < len(b); j++ {
			if b[j] == ',' || b[j] == '}' || b[j] == ']' {
				return j
			}
		}
		return -1
	}
}
