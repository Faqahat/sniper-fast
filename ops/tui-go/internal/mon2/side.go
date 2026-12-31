package mon2

import (
	"path/filepath"

	"dipmon/internal/core"
)

// SideFiles: the optional journals followed besides the run (an FRA engine's journal for its MH3 line on OTHER; the run's
// observatory file for the re-arm paper on ARMS).
type SideFiles struct {
	FRAName string
	FRA     *Acc
	fra     *core.Tail
	RA      *RAShadow
	// WantRA: is the observatory file wanted now? nil = yes. (It can be hundreds of MB, and only the OLD re-arm paper is in it: a run with
	// the new paper reads it when p is pressed.)
	WantRA func() bool
}

// ForRun: a copy following the run's observatory file too (obs "" = none).
func (s *SideFiles) ForRun(obs string) *SideFiles {
	c := &SideFiles{}
	if s != nil {
		c.FRAName, c.FRA, c.fra, c.WantRA = s.FRAName, s.FRA, s.fra, s.WantRA
	}
	if obs != "" {
		c.RA = NewRAShadow(obs)
	}
	return c
}

// StepAll reads the side files to their end (the screens / snapshot paths).
func (s *SideFiles) StepAll() {
	if s == nil {
		return
	}
	if s.wantRA() {
		s.RA.Step(0)
	}
	s.Step()
}

func (s *SideFiles) wantRA() bool { return s.RA != nil && (s.WantRA == nil || s.WantRA()) }

// NewSideFiles: fra = an FRA journal ("" = none).
func NewSideFiles(fra string) *SideFiles {
	s := &SideFiles{}
	if fra != "" {
		s.FRAName = filepath.Base(fra)
		s.FRA = NewAcc()
		s.fra = core.NewTail(fra)
	}
	return s
}

// Step reads what the side journals wrote since the last step (at most 64 MB each; a replaced file starts over).
func (s *SideFiles) Step() {
	if s == nil {
		return
	}
	if s.wantRA() {
		s.RA.Step(64 << 20)
	}
	if s.fra == nil {
		return
	}
	for i := 0; i < 16; i++ {
		lines := s.fra.Read(4 << 20)
		if s.fra.Reset {
			s.fra = core.NewTail(s.fra.Path)
			s.FRA = NewAcc()
			continue
		}
		for _, l := range lines {
			if ev := EvOf(l); ev != nil && (len(ev) > 4 && string(ev[:4]) == "mh3_" || string(ev) == "run_start") {
				s.FRA.Feed(ev, l)
			}
		}
		if s.fra.Pending() == 0 {
			return
		}
	}
}
