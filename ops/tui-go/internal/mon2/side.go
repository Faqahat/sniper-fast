package mon2

import (
	"path/filepath"

	"dipmon/internal/core"
)

// SideFiles: the optional journals the OTHER tab follows besides the run (an FRA engine's journal for its MH3 line).
type SideFiles struct {
	FRAName string
	FRA     *Acc
	fra     *core.Tail
}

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
	if s == nil || s.fra == nil {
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
