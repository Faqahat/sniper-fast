package mon2

// The checkpoint: a snapshot of the loaded state (the v1 model, v2's accumulator, both files' offsets) written next to
// the journals (<dir>/.dipmon2/<run>.v3state; the user's cache dir when that is not writable). A restart reads it and
// continues from its offsets instead of reading the journal from its start. It is used only when the files are the
// same ones (the journal's name, its first 64 KB and the 4 KB before the offset, the log's the same; NOT the inode, so a snapshot
// made from a copy on another machine can be put next to the original: `--warm`) and the build
// has the same state layout (a schema hash). Journals under CkMinBytes are not checkpointed (they load in well under a
// second); the newest CkKeep snapshots in a directory are kept, older ones removed.

import (
	"bufio"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"syscall"
	"time"

	"dipmon/internal/core"
)

var (
	CkMinBytes  int64 = 32 << 20         // journals smaller than this are not checkpointed
	CkEvery           = 10 * time.Minute // live: at most one save per this
	CkGrowLive  int64 = 32 << 20         // live: and only after the journal grew this much
	CkGrowFinal int64 = 8 << 20          // on quit: after this much growth
	CkKeep            = 3                // snapshots kept per directory
)

const ckMagic = "dipmon2-state"

// (The file's name ends in .v3state since MARKHOR: the build before writes .v2state with another layout; under one name each would throw
// away the other's and read the whole live journal again.)

type ckState struct {
	Model *core.Model
	Acc   *Acc
	JOff  int64
	JBuf  []byte
	LOff  int64
	LBuf  []byte
}

type ckMeta struct {
	Magic   string `json:"magic"`
	Schema  string `json:"schema"`
	Journal string `json:"journal"`
	Dev     uint64 `json:"dev"`
	Ino     uint64 `json:"ino"`
	Off     int64  `json:"off"`
	Head    string `json:"head"`
	Tail    string `json:"tail"`
	Log     string `json:"log"`
	LDev    uint64 `json:"ldev"`
	LIno    uint64 `json:"lino"`
	LOff    int64  `json:"loff"`
	LTail   string `json:"ltail"`
	Saved   int64  `json:"saved"`
	Body    int64  `json:"body"`
	SaveMs  int64  `json:"save_ms"`
}

// Checkpoint: one run's snapshot file.
type Checkpoint struct {
	Path     string // "" until a directory exists for it (it is created by the first save)
	jsonl    string
	log      string
	override string
	lastOff  int64
	lastSave time.Time
	Err      string // the last save / load problem ("" = none)
	Saved    int    // saves made
	SaveMs   int64  // the last save's time
	LoadMs   int64  // the resume's decode time
	Bytes    int64  // the last snapshot's size
}

var schemaHash = SchemaHash(reflect.TypeOf(ckState{}))

// CacheDir: the checkpoint directory for a journal (override "" = <its dir>/.dipmon2 when writable, else the user's
// cache dir); "" when none is usable.
func CacheDir(journal, override string) string {
	if override != "" {
		if os.MkdirAll(override, 0o755) == nil && writable(override) {
			return override
		}
		return ""
	}
	abs, err := filepath.Abs(journal)
	if err != nil {
		return ""
	}
	d := filepath.Join(filepath.Dir(abs), ".dipmon2")
	if os.MkdirAll(d, 0o755) == nil && writable(d) {
		return d
	}
	if uc, err := os.UserCacheDir(); err == nil {
		h := sha256.Sum256([]byte(filepath.Dir(abs)))
		d = filepath.Join(uc, "dipmon2", hex.EncodeToString(h[:6]))
		if os.MkdirAll(d, 0o755) == nil && writable(d) {
			return d
		}
	}
	return ""
}

// ExistingCacheDir: the directory CacheDir would use, only when it already exists (never creates one; "" = none).
func ExistingCacheDir(journal, override string) string {
	isDir := func(d string) bool {
		st, err := os.Stat(d)
		return err == nil && st.IsDir()
	}
	if override != "" {
		if isDir(override) {
			return override
		}
		return ""
	}
	abs, err := filepath.Abs(journal)
	if err != nil {
		return ""
	}
	if d := filepath.Join(filepath.Dir(abs), ".dipmon2"); isDir(d) {
		return d
	}
	if uc, err := os.UserCacheDir(); err == nil {
		h := sha256.Sum256([]byte(filepath.Dir(abs)))
		if d := filepath.Join(uc, "dipmon2", hex.EncodeToString(h[:6])); isDir(d) {
			return d
		}
	}
	return ""
}

func writable(d string) bool {
	f, err := os.CreateTemp(d, ".w*")
	if err != nil {
		return false
	}
	n := f.Name()
	f.Close()
	os.Remove(n)
	return true
}

// OpenCheckpoint: the checkpoint of a run (nothing is created until the first save).
func OpenCheckpoint(jsonl, log, dir string) *Checkpoint {
	c := &Checkpoint{jsonl: jsonl, log: log, override: dir}
	if d := ExistingCacheDir(jsonl, dir); d != "" {
		c.Path = filepath.Join(d, c.base())
	}
	return c
}

func (c *Checkpoint) base() string {
	return strings.TrimSuffix(filepath.Base(c.jsonl), ".jsonl") + ".v3state"
}

func fileID(p string) (dev, ino uint64, size int64, ok bool) {
	fi, err := os.Stat(p)
	if err != nil {
		return 0, 0, 0, false
	}
	if st, k := fi.Sys().(*syscall.Stat_t); k {
		return uint64(st.Dev), st.Ino, fi.Size(), true
	}
	return 0, 0, fi.Size(), true
}

// hashRange: sha256 of p[from, to) (hex, 16 chars); "" when it cannot be read.
func hashRange(p string, from, to int64) string {
	if to <= from {
		return "-"
	}
	f, err := os.Open(p)
	if err != nil {
		return ""
	}
	defer f.Close()
	b := make([]byte, to-from)
	if _, err := f.ReadAt(b, from); err != nil {
		return ""
	}
	h := sha256.Sum256(b)
	return hex.EncodeToString(h[:8])
}

func (c *Checkpoint) meta(src *core.Source) (ckMeta, bool) {
	m := ckMeta{Magic: ckMagic, Schema: schemaHash, Journal: src.JSONL, Log: src.Log, Off: src.TJ.Off, LOff: src.TL.Off}
	var ok bool
	m.Dev, m.Ino, _, ok = fileID(src.JSONL)
	if !ok {
		return m, false
	}
	m.Head = hashRange(src.JSONL, 0, min(m.Off, 64<<10))
	m.Tail = hashRange(src.JSONL, max(0, m.Off-4096), m.Off)
	if m.Head == "" || m.Tail == "" {
		return m, false
	}
	if m.LOff > 0 {
		m.LDev, m.LIno, _, ok = fileID(src.Log)
		if !ok {
			return m, false
		}
		m.LTail = hashRange(src.Log, max(0, m.LOff-4096), m.LOff)
	}
	return m, true
}

// MaybeSave writes a snapshot when one is due (the initial load's end, live every CkEvery after CkGrowLive, a quit
// after CkGrowFinal).
func (c *Checkpoint) MaybeSave(L *Loader, final bool) {
	src := L.Ctx.Src
	off := src.TJ.Off
	if off < CkMinBytes {
		return
	}
	if c.lastOff == 0 && L.Resumed {
		c.lastOff, c.lastSave = L.ResumeAt, time.Now()
	}
	grow := off - c.lastOff
	switch {
	case final:
		if grow < CkGrowFinal {
			return
		}
	case c.Saved == 0 && !L.Resumed:
		// the first full load: save now
	case c.Saved == 0 && L.Resumed && grow >= CkGrowLive:
	default:
		if time.Since(c.lastSave) < CkEvery || grow < CkGrowLive {
			return
		}
	}
	if err := c.Save(L); err != nil {
		c.Err = err.Error()
	}
}

// Save writes the snapshot now (to a temporary file, then renamed over the old one).
func (c *Checkpoint) Save(L *Loader) error {
	t0 := time.Now()
	src := L.Ctx.Src
	m, ok := c.meta(src)
	if !ok {
		return errors.New("checkpoint: cannot read the files")
	}
	if c.Path == "" {
		d := CacheDir(c.jsonl, c.override)
		if d == "" {
			return errors.New("checkpoint: no writable directory")
		}
		c.Path = filepath.Join(d, c.base())
	}
	st := &ckState{Model: src.Model, Acc: L.Acc, JOff: src.TJ.Off, JBuf: src.TJ.Buf, LOff: src.TL.Off, LBuf: src.TL.Buf}
	tmp, err := os.CreateTemp(filepath.Dir(c.Path), ".tmp-*.v3state")
	if err != nil {
		return err
	}
	tn := tmp.Name()
	defer os.Remove(tn)
	// the header line is written last (its body size), so reserve it: write the body after a fixed-size header
	const hdr = 1024
	if _, err := tmp.Write(make([]byte, hdr)); err != nil {
		tmp.Close()
		return err
	}
	n, err := Encode(tmp, st)
	if err != nil {
		tmp.Close()
		return err
	}
	m.Body, m.Saved = n, time.Now().Unix()
	m.SaveMs = time.Since(t0).Milliseconds()
	h, _ := json.Marshal(m)
	if len(h) >= hdr-1 {
		tmp.Close()
		return errors.New("checkpoint: header too long")
	}
	line := append(h, '\n')
	pad := make([]byte, hdr)
	copy(pad, line)
	for i := len(line); i < hdr; i++ {
		pad[i] = ' '
	}
	if _, err := tmp.WriteAt(pad, 0); err != nil {
		tmp.Close()
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	if err := os.Rename(tn, c.Path); err != nil {
		return err
	}
	c.lastOff, c.lastSave = src.TJ.Off, time.Now()
	c.Saved++
	c.SaveMs = time.Since(t0).Milliseconds()
	c.Bytes = n + hdr
	c.Err = ""
	prune(filepath.Dir(c.Path), c.Path)
	return nil
}

// Load reads the snapshot when it matches the files.
func (c *Checkpoint) Load() (*ckState, bool) {
	t0 := time.Now()
	if c.Path == "" {
		return nil, false
	}
	f, err := os.Open(c.Path)
	if err != nil {
		return nil, false
	}
	defer f.Close()
	br := bufio.NewReaderSize(f, 1<<20)
	h := make([]byte, 1024)
	if _, err := io.ReadFull(br, h); err != nil {
		c.Err = "checkpoint: short header"
		return nil, false
	}
	var m ckMeta
	if i := strings.IndexByte(string(h), '\n'); i < 0 || json.Unmarshal(h[:i], &m) != nil {
		c.Err = "checkpoint: bad header"
		return nil, false
	}
	if why := c.check(m); why != "" {
		c.Err = "checkpoint not used: " + why
		return nil, false
	}
	st := &ckState{}
	if err := Decode(br, st); err != nil || st.Model == nil || st.Acc == nil {
		c.Err = "checkpoint: decode failed"
		return nil, false
	}
	core.Fadvise(f, 0, m.Body+1024)
	c.lastOff, c.lastSave = m.Off, time.Unix(m.Saved, 0)
	c.LoadMs = time.Since(t0).Milliseconds()
	c.Bytes = m.Body + 1024
	return st, true
}

func (c *Checkpoint) check(m ckMeta) string {
	if m.Magic != ckMagic {
		return "not a snapshot"
	}
	if m.Schema != schemaHash {
		return "written by another build"
	}
	if filepath.Base(m.Journal) != filepath.Base(c.jsonl) {
		return "another journal"
	}
	_, _, size, ok := fileID(c.jsonl)
	if !ok || size < m.Off {
		return "the journal was replaced or truncated"
	}
	if hashRange(c.jsonl, 0, min(m.Off, 64<<10)) != m.Head || hashRange(c.jsonl, max(0, m.Off-4096), m.Off) != m.Tail {
		return "the journal's bytes differ"
	}
	if m.LOff > 0 {
		_, _, lsize, ok := fileID(c.log)
		if !ok || lsize < m.LOff || hashRange(c.log, max(0, m.LOff-4096), m.LOff) != m.LTail {
			return "the log was replaced or truncated"
		}
	}
	return ""
}

// Usable: a snapshot of this run is there and fits its files (its header and 72 KB of the journal are read, not its body).
func (c *Checkpoint) Usable() bool {
	if c == nil || c.Path == "" {
		return false
	}
	f, err := os.Open(c.Path)
	if err != nil {
		return false
	}
	defer f.Close()
	h := make([]byte, 1024)
	if _, err := io.ReadFull(f, h); err != nil {
		return false
	}
	var m ckMeta
	i := strings.IndexByte(string(h), '\n')
	return i >= 0 && json.Unmarshal(h[:i], &m) == nil && c.check(m) == ""
}

// Apply puts the state into a fresh source (before its first read).
func (s *ckState) Apply(src *core.Source) {
	src.Model = s.Model
	src.TJ.Off, src.TJ.Buf = s.JOff, s.JBuf
	src.TL.Off, src.TL.Buf = s.LOff, s.LBuf
}

// newestRun: the snapshot file of the highest run number in dir ("" = none): the live run's, most of the time. Opening older runs must
// not push it out: the next start would read the live journal from its beginning.
func newestRun(names []string) string {
	best, bn := "", -1
	for _, n := range names {
		if _, r, ok := core.RunInfo(strings.TrimSuffix(n, ".v3state") + ".jsonl"); ok && r > bn {
			best, bn = n, r
		}
	}
	return best
}

// prune keeps the newest CkKeep snapshots in dir (the current one and the newest run's always) and removes stale temporary files.
func prune(dir, keep string) {
	ents, err := os.ReadDir(dir)
	if err != nil {
		return
	}
	type fe struct {
		p string
		t time.Time
	}
	var fs []fe
	var names []string
	for _, e := range ents {
		if strings.HasSuffix(e.Name(), ".v3state") && !strings.HasPrefix(e.Name(), ".") {
			names = append(names, e.Name())
		}
	}
	newest := newestRun(names)
	for _, e := range ents {
		n := e.Name()
		info, err := e.Info()
		if err != nil {
			continue
		}
		p := filepath.Join(dir, n)
		if strings.HasPrefix(n, ".tmp-") && time.Since(info.ModTime()) > time.Hour {
			os.Remove(p)
			continue
		}
		if strings.HasSuffix(n, ".v3state") && p != keep && n != newest {
			fs = append(fs, fe{p, info.ModTime()})
		}
	}
	sort.Slice(fs, func(i, j int) bool { return fs[i].t.After(fs[j].t) })
	for i, f := range fs {
		if i >= CkKeep-1 {
			os.Remove(f.p)
		}
	}
}
