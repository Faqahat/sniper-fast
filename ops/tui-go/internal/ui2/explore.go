package ui2

// The run list (dipview v2): dipmon v1's run explorer with a summary cache (one small JSON file per run next to the
// journals, keyed by the files' size and mtime) and v2's loader (lean, resumed from a checkpoint), so the list opens
// at once after the first time and only a running (growing) run is read again, incrementally.

import (
	"encoding/json"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
	"dipmon/internal/ui"
)

// SumCache: the explorer's summaries on disk.
type SumCache struct{ Dir string }

type sumFile struct {
	Key    string     `json:"key"`
	Region string     `json:"region"`
	N      int        `json:"n"`
	Sum    *ui.RunSum `json:"sum"`
	// JSize: the journal's size when the summary was made (an ended run with the same one is the same run, whatever its file times: a summary
	// made from a copy on another machine fits too)
	JSize int64 `json:"jsize,omitempty"`
}

func jsize(p string) int64 {
	if st, err := os.Stat(p); err == nil {
		return st.Size()
	}
	return -1
}

// NewSumCache: the cache of a runs directory (nil when no directory is writable).
func NewSumCache(runsDir, override string) *SumCache {
	d := mon2.CacheDir(filepath.Join(runsDir, "x.jsonl"), override)
	if d == "" {
		return nil
	}
	return &SumCache{Dir: d}
}

// ExistingSumCache: the cache of a runs directory when it exists (read-only lookups: nothing is created).
func ExistingSumCache(runsDir, override string) *SumCache {
	d := mon2.ExistingCacheDir(filepath.Join(runsDir, "x.jsonl"), override)
	if d == "" {
		return nil
	}
	return &SumCache{Dir: d}
}

func (c *SumCache) path(tag string) string { return filepath.Join(c.Dir, tag+".sum.json") }

// Get: the run's summary when its files did not change since it was computed.
func (c *SumCache) Get(r ui.RunEntry) *ui.RunSum {
	if c == nil {
		return nil
	}
	data, err := os.ReadFile(c.path(r.Tag))
	if err != nil {
		return nil
	}
	var f sumFile
	if json.Unmarshal(data, &f) != nil || f.Sum == nil || (f.Key != ui.RunKey(r) && !(f.JSize > 0 && !r.Running && f.JSize == jsize(r.JSONL))) {
		return nil
	}
	f.Sum.Key = ui.RunKey(r)
	return f.Sum
}

// Put saves a run's summary (atomically).
func (c *SumCache) Put(r ui.RunEntry, s *ui.RunSum) {
	if c == nil || s == nil {
		return
	}
	data, err := json.Marshal(sumFile{Key: ui.RunKey(r), Region: r.Region, N: r.N, Sum: s, JSize: jsize(r.JSONL)})
	if err != nil {
		return
	}
	tmp, err := os.CreateTemp(c.Dir, ".tmp-*.sum.json")
	if err != nil {
		return
	}
	tn := tmp.Name()
	_, err = tmp.Write(data)
	if e2 := tmp.Close(); err == nil && e2 == nil {
		_ = os.Rename(tn, c.path(r.Tag))
	}
	os.Remove(tn)
}

// Normal: the win rate of the region's last 5 ended runs before run n from the cache (ok = any).
func (c *SumCache) Normal(region string, n int) (float64, int, bool) {
	if c == nil {
		return 0, 0, false
	}
	ents, err := os.ReadDir(c.Dir)
	if err != nil {
		return 0, 0, false
	}
	var fs []sumFile
	for _, e := range ents {
		if !strings.HasSuffix(e.Name(), ".sum.json") || strings.HasPrefix(e.Name(), ".") {
			continue
		}
		data, err := os.ReadFile(filepath.Join(c.Dir, e.Name()))
		if err != nil {
			continue
		}
		var f sumFile
		if json.Unmarshal(data, &f) != nil || f.Sum == nil || !strings.EqualFold(f.Region, region) || f.N >= n || f.Sum.Status != "ENDED" || f.Sum.Trades == 0 {
			continue
		}
		fs = append(fs, f)
	}
	sort.Slice(fs, func(i, j int) bool { return fs[i].N > fs[j].N })
	var w, t int
	for i, f := range fs {
		if i >= 5 {
			break
		}
		w += f.Sum.Wins
		t += f.Sum.Trades
	}
	if t == 0 {
		return 0, 0, false
	}
	return float64(w) / float64(t), t, true
}

// Explorer: v1's explorer wired to the cache and v2's loader.
func Explorer(dir string, o ui.Options, price *core.Price, cacheDir string) (*ui.Explorer, *SumCache) {
	e := ui.NewExplorer(dir, o, price)
	c := NewSumCache(dir, cacheDir)
	if c != nil {
		e.Cache = c
	}
	e.CacheOnly = true
	e.CanFollow = func(r ui.RunEntry) bool {
		if cacheDir == "off" {
			return false
		}
		return mon2.OpenCheckpoint(r.JSONL, r.Log, cacheDir).Usable()
	}
	e.NewCtx = func(path string, price *core.Price) *core.Ctx {
		ctx := mon2.NewCtx(path, "", "", price, false, 50)
		L := mon2.NewLoader(ctx, mon2.Options{CacheDir: cacheDir, LogKeep: 50})
		L.Begin() // continue from the run's checkpoint when there is one
		return ctx
	}
	return e, c
}
