// dipmon v2: the redesigned live monitor for the pump.fun dip bot. Five tabs (NOW, TRADES, FILTERS, OTHER, LOG) over
// dipmon v1's accounting (internal/core: NET is v1's RUN P&L to the lamport), a lean load and a checkpoint so long
// runs open fast, and the run list (--view) with a summary cache. Read-only, like v1.
//
//	sudo dipmon-v2                         the running engine's run, else the newest run in /root/prod/runs
//	sudo dipmon-v2 --run 126               /root/prod/runs/dip_ams_r126.* (--region ams|fra when both exist)
//	sudo dipmon-v2 --view                  the run list (enter opens a run, q there comes back)
//	dipmon-v2 --file X.jsonl --snapshot    a plain-text summary (--json: the board), then exit
package main

import (
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"

	"dipmon/internal/core"
	"dipmon/internal/mon2"
	"dipmon/internal/ui"
	"dipmon/internal/ui2"
)

const version = "2.0"

const defaultDir = "/root/prod/runs"

type floatFlag struct {
	v   float64
	set bool
}

func (f *floatFlag) String() string { return strconv.FormatFloat(f.v, 'g', -1, 64) }
func (f *floatFlag) Set(s string) error {
	v, err := strconv.ParseFloat(s, 64)
	if err != nil {
		return err
	}
	f.v, f.set = v, true
	return nil
}

type intFlag struct {
	v   int
	set bool
}

func (f *intFlag) String() string { return strconv.Itoa(f.v) }
func (f *intFlag) Set(s string) error {
	v, err := strconv.Atoi(s)
	if err != nil {
		return err
	}
	f.v, f.set = v, true
	return nil
}

func die(format string, a ...any) {
	fmt.Fprintf(os.Stderr, "dipmon-v2: "+format+"\n", a...)
	os.Exit(1)
}

// renice: nice 19 and the idle I/O class for every thread (like dipmon v1), so the monitor never competes with the engine.
func renice() {
	const ioprioWhoProcess, ioprioClassIdle, ioprioSetSyscall = 1, 3, 251 // x86_64
	tids := []int{0}
	if ents, err := os.ReadDir("/proc/self/task"); err == nil {
		tids = tids[:0]
		for _, e := range ents {
			if n, err := strconv.Atoi(e.Name()); err == nil {
				tids = append(tids, n)
			}
		}
	}
	for _, tid := range tids {
		if p, err := syscall.Getpriority(syscall.PRIO_PROCESS, tid); err == nil && 20-p < 19 {
			_ = syscall.Setpriority(syscall.PRIO_PROCESS, tid, 19)
		}
		if runtime.GOARCH == "amd64" {
			_, _, _ = syscall.Syscall(ioprioSetSyscall, ioprioWhoProcess, uintptr(tid), ioprioClassIdle<<13)
		}
	}
}

func mtime(p string) float64 {
	st, err := os.Stat(p)
	if err != nil {
		return 0
	}
	return float64(st.ModTime().UnixNano()) / 1e9
}

// findRun: --file, --run N in --dir, the running engine's run, else the newest run file (dipmon v1's rules).
func findRun(file, dir, region string, run intFlag) string {
	if file != "" {
		return file
	}
	if run.set {
		var cands []string
		regs := []string{"ams", "fra"}
		if region != "" {
			regs = []string{region}
		}
		for _, rg := range regs {
			tag := "dip_r" + strconv.Itoa(run.v)
			if rg == "ams" {
				tag = "dip_ams_r" + strconv.Itoa(run.v)
			}
			p := core.PyJoin(dir, tag+".jsonl")
			_, e1 := os.Stat(p)
			_, e2 := os.Stat(strings.TrimSuffix(p, ".jsonl") + ".log")
			if e1 == nil || e2 == nil {
				cands = append(cands, p)
			}
		}
		if len(cands) == 1 {
			return cands[0]
		}
		if len(cands) > 1 {
			die("both dip_ams_r%d and dip_r%d are in %s: pass --region ams|fra", run.v, run.v, dir)
		}
		if f, err := os.Open(dir); err != nil {
			die("cannot read %s (the run files are root-only: sudo dipmon-v2 ...)", dir)
		} else {
			f.Close()
		}
		die("no run %d in %s", run.v, dir)
	}
	if eng := core.FindEngines(); len(eng) > 0 {
		sort.SliceStable(eng, func(i, j int) bool { return mtime(eng[i].Log) > mtime(eng[j].Log) })
		return eng[0].Log
	}
	ents, err := os.ReadDir(dir)
	if err != nil {
		if os.IsPermission(err) {
			die("cannot read %s (the run files are root-only: sudo dipmon-v2 ...)", dir)
		}
		die("no %s here; pass --dir DIR, --file X.jsonl or --run N", dir)
	}
	best, bestT := "", -1.0
	for _, e := range ents {
		if _, _, ok := core.RunInfo(e.Name()); !ok {
			continue
		}
		p := core.PyJoin(dir, e.Name())
		if t := mtime(p); t > bestT {
			best, bestT = p, t
		}
	}
	if best == "" {
		die("no running engine and no dip_*rN.jsonl in %s", dir)
	}
	return best
}

func parseSize(s string) (int, int, bool) {
	w, h, ok := strings.Cut(strings.ToLower(strings.TrimSpace(s)), "x")
	if !ok {
		return 0, 0, false
	}
	wi, e1 := strconv.Atoi(w)
	hi, e2 := strconv.Atoi(h)
	if e1 != nil || e2 != nil || wi <= 0 || hi <= 0 {
		return 0, 0, false
	}
	return wi, hi, true
}

func main() {
	fs := flag.NewFlagSet("dipmon-v2", flag.ExitOnError)
	fs.Usage = func() {
		fmt.Fprintf(os.Stderr, "usage: dipmon-v2 [options]\n\ndipmon v2 (%s): read-only live monitor for a dip-bot run (the engine's .jsonl + .log)\n\noptions:\n", version)
		fs.VisitAll(func(f *flag.Flag) {
			if f.Usage == "" {
				return
			}
			name, usage := flag.UnquoteUsage(f)
			arg := "--" + f.Name
			if name != "" {
				arg += " " + strings.ToUpper(name)
			}
			def := ""
			if f.DefValue != "" && f.DefValue != "false" && f.DefValue != "0" {
				def = " (default " + f.DefValue + ")"
			}
			fmt.Fprintf(os.Stderr, "  %-22s %s%s\n", arg, usage, def)
		})
	}
	file := fs.String("file", "", "a run's records (X.jsonl); its .log is read from next to it")
	logp := fs.String("log", "", "the text log (default: the .jsonl's name with .log)")
	var run intFlag
	fs.Var(&run, "run", "run number N: <dir>/dip_ams_rN or dip_rN")
	region := fs.String("region", "", "with --run: ams | fra")
	dir := fs.String("dir", defaultDir, "run files directory")
	budget := fs.String("budget", "", "the dip budget file (default: <dir>/../dip_budget_ams.json or dip_budget.json)")
	calibF := fs.String("calib", "", "the Filters calibration table (JSON; default: the embedded table; none = raw paper)")
	gcrSeed := fs.String("gcr-seed", "", "the bad-creator ledger seed (default /root/dip/gcr_seed.json if it exists)")
	snapshot := fs.Bool("snapshot", false, "print a plain-text summary and exit (no UI)")
	jsonOut := fs.Bool("json", false, "with --snapshot: the board as JSON (lamports / SOL)")
	var usd floatFlag
	fs.Var(&usd, "usd", "fixed SOL/USD price (no network)")
	noUSD := fs.Bool("no-usd", false, "no price fetch")
	ascii := fs.Bool("ascii", false, "ASCII only (no Unicode glyphs)")
	noColor := fs.Bool("no-color", false, "monochrome")
	interval := fs.Float64("interval", 1.0, "refresh seconds, 0.5-5")
	loadDuty := fs.Float64("load-duty", 0.5, "initial load: sleep this many times each chunk's work time (the process runs at nice 19 / idle I/O)")
	sound := fs.String("sound", "all", "terminal bell on closed trades: all | off")
	mouse := fs.Bool("mouse", false, "capture the mouse at start (M toggles)")
	noLinks := fs.Bool("no-links", false, "no OSC 8 hyperlinks")
	cacheDir := fs.String("cache", "", "checkpoint / summary directory (default <dir>/.dipmon2, else the user's cache dir; off = none)")
	full := fs.Bool("full", false, "load every record into every v1 section (no lean load, no checkpoint; slower)")
	fraFile := fs.String("fra-file", "", "an FRA journal (dip_rN.jsonl): its MH3 line on OTHER")
	obsF := fs.String("obs-file", "", "the run's observatory file: the re-arm paper on ARMS (default <run>.obs.jsonl next to the journal; off = none)")
	flashFile := fs.String("flash-file", "", "a FLASH probe journal / report: its line on OTHER")
	payoutLog := fs.String("payout-log", "", "the payout-snipe bot's log (run_live.log): its line on OTHER")
	blocklist := fs.String("blocklist", "", "the blocklist file (default: the path in the run's run_start)")
	screen := fs.String("screen", "", "render the UI once at WxH as plain text to stdout, then exit (--tab, --page)")
	tab := fs.Int("tab", 1, "with --screen: the tab 1-6")
	page := fs.String("page", "", "with --screen: help | detail | loading | arm:KEY (ARMS with an arm selected: t2, rearm, sch, gd, mh1, ...)")
	screens := fs.String("screens", "", "write text screenshots of every tab to DIR and exit")
	sizes := fs.String("sizes", "200x50,120x40,80x30,50x30", "with --screens: WxH list")
	screensColor := fs.Bool("screens-ansi", false, "with --screen(s): keep the colors (ANSI)")
	var nowF floatFlag
	fs.Var(&nowF, "now", "")
	assume := fs.Bool("assume-running", false, "")
	golden := fs.Bool("golden", false, "")
	showVersion := fs.Bool("version", false, "print the version")
	view := fs.Bool("view", strings.HasPrefix(filepath.Base(os.Args[0]), "dipview"), "the run list (every run in --dir; enter opens one)")
	listOnly := fs.Bool("list", false, "with --view: print the runs as text, then exit")
	buildMissing := fs.Bool("build-missing", false, "with --view / --list: also read every run without a saved summary (GBs; never on the live server)")
	warm := fs.Bool("warm", false, "read the run once, write its snapshot into --cache, then exit (on another machine, from a copy of the run)")
	timing := fs.Bool("timing", false, "with --snapshot: print the load time and the checkpoint use to stderr")
	_ = fs.Parse(os.Args[1:])
	if *showVersion {
		fmt.Println("dipmon-v2 " + version)
		return
	}
	if *region != "" && *region != "ams" && *region != "fra" {
		fmt.Fprintln(os.Stderr, "dipmon-v2: argument --region: invalid choice: '"+*region+"' (choose from 'ams', 'fra')")
		os.Exit(2)
	}
	renice()
	if t := os.Getenv("TERM"); t == "" || t == "dumb" || t == "unknown" {
		_ = os.Setenv("TERM", "xterm-256color")
	}
	core.SetASCII(*ascii)
	if *cacheDir == "off" {
		// both the checkpoint and the summary cache are off
	}
	uo := ui.Options{Interval: *interval, LoadDuty: *loadDuty, NoColor: *noColor, ASCII: *ascii, NoLinks: *noLinks, Mouse: *mouse, Version: version, Golden: *golden, Sound: "off", NoAnim: true}
	o2 := ui2.Options{Interval: *interval, LoadDuty: *loadDuty, NoColor: *noColor, ASCII: *ascii, Mouse: *mouse, NoLinks: *noLinks, Golden: *golden, Sound: *sound, Version: version}
	o2.Extras = mon2.Extras{Flash: *flashFile, Payout: *payoutLog, Blocklist: *blocklist}
	if *fraFile != "" {
		o2.Side = mon2.NewSideFiles(*fraFile)
	}
	obsFlag = *obsF
	mopt := mon2.Options{Full: *full, CacheDir: *cacheDir}

	if *view {
		os.Exit(runList(*dir, uo, o2, mopt, usd, *noUSD, *listOnly, *buildMissing, *screen, *screensColor, nowF))
	}
	path := findRun(*file, *dir, *region, run)
	price := core.NewPrice(usd.v, !*noUSD)
	ctx := mon2.NewCtx(path, *logp, *budget, price, *assume, 3000)
	if nowF.set {
		ctx.FixedNow = nowF.v
	}
	ctx.GcrSeed = *gcrSeed
	if *calibF == "none" {
		ctx.NoCalib = true
	} else if *calibF != "" {
		c, err := core.LoadCalib(*calibF)
		if err != nil {
			die("--calib %s: %v", *calibF, err)
		}
		ctx.Calib = c
	}
	if !ctx.Src.Exists() {
		die("%s not found", ctx.Src.JSONL)
	}
	L := mon2.NewLoader(ctx, mopt)
	normal(ctx, &o2, mopt.CacheDir)
	o2.Side = o2.Side.ForRun(obsFor(path))
	o2.Side.WantRA = wantRA(L)
	if *warm {
		os.Exit(warmUp(L, ctx))
	}
	if *snapshot || *screens != "" || *screen != "" {
		t0 := time.Now()
		duty := *loadDuty
		if *screens != "" || *screen != "" {
			duty = 0
		}
		L.LoadAll(mon2.Chunk, duty)
		o2.Side.StepAll()
		loadT := time.Since(t0)
		ctx.Engine.Sample()
		if price.Net && func() bool { u, _, _, _, _, _ := price.Get(); return u == 0 }() && *screens == "" && *screen == "" {
			price.FetchOnce(4 * time.Second)
		}
		if *timing {
			ck := L.Checkpoint()
			s := fmt.Sprintf("dipmon-v2: loaded %s in %.3f s", ctx.Src.JSONL, loadT.Seconds())
			if L.Resumed {
				s += fmt.Sprintf(" (resumed from the checkpoint at %d bytes, decode %d ms)", L.ResumeAt, ck.LoadMs)
			}
			if ck != nil && ck.Saved > 0 {
				s += fmt.Sprintf("; checkpoint saved %d bytes in %d ms", ck.Bytes, ck.SaveMs)
			}
			if ck != nil && ck.Err != "" {
				s += "; " + ck.Err
			}
			fmt.Fprintln(os.Stderr, s+"; "+readIO())
		}
		if *screens != "" {
			var sz [][2]int
			for _, x := range strings.Split(*sizes, ",") {
				w, h, ok := parseSize(x)
				if !ok {
					die("bad size %q", x)
				}
				sz = append(sz, [2]int{w, h})
			}
			files, err := ui2.DumpScreens(ctx, L, o2, *screens, sz, *screensColor)
			if err != nil {
				die("%v", err)
			}
			for _, f := range files {
				fmt.Println(f)
			}
			return
		}
		if *screen != "" {
			w, h, ok := parseSize(*screen)
			if !ok {
				die("bad --screen %q (WxH)", *screen)
			}
			fmt.Print(ui2.RenderScreen(ctx, L, o2, w, h, *tab-1, *page, *screensColor))
			return
		}
		v := core.BuildView(ctx, -1)
		x := o2.Extras
		if o2.Side != nil {
			o2.Side.Step()
			x.FRA, x.FRAName, x.RA = o2.Side.FRA, o2.Side.FRAName, o2.Side.RA
		}
		x.NowS = v.NowNS() / 1e9
		b := mon2.Build(ctx, v, L.Acc, x)
		if *jsonOut {
			fmt.Println(b.JSON())
		} else {
			fmt.Print(ui2.SnapshotText(ctx, L, o2, b))
		}
		return
	}
	price.Start()
	os.Exit(ui2.Run(ctx, L, o2))
}

// wantRA: the observatory file is read at once only when it was asked for by name, or when it holds the run's only re-arm paper.
func wantRA(L *mon2.Loader) func() bool {
	return func() bool { return obsFlag != "" || L.Acc.P70 == nil }
}

// readIO: what this process has read so far (/proc/self/io): rchar = through read calls, read_bytes = from the disk.
func readIO() string {
	b, err := os.ReadFile("/proc/self/io")
	if err != nil {
		return "io unknown"
	}
	return "io " + strings.Join(strings.Fields(string(b))[:4], " ") + " " + strings.Join(strings.Fields(string(b))[8:10], " ")
}

// warmUp: the whole run read here, its snapshot written: next to the original journal on the live server the monitor starts from it.
func warmUp(L *mon2.Loader, ctx *core.Ctx) int {
	t0 := time.Now()
	mon2.CkMinBytes = 0
	L.LoadAll(mon2.Chunk, 0)
	ck := L.Checkpoint()
	if ck == nil {
		die("--warm needs --cache DIR")
	}
	if ck.Saved == 0 {
		if err := ck.Save(L); err != nil {
			die("--warm: %v", err)
		}
	}
	fmt.Printf("%s: read to byte %d (log %d) in %.0f s; snapshot %s, %d bytes; %s\n", ctx.Src.JSONL, ctx.Src.TJ.Off, ctx.Src.TL.Off, time.Since(t0).Seconds(), ck.Path, ck.Bytes, readIO())
	return 0
}

// normal: the previous runs' win rate from the run list's cache (the NOW line's "normal").
func normal(ctx *core.Ctx, o *ui2.Options, cacheDir string) {
	if !ctx.Src.HasRun {
		return
	}
	var dirs []string
	if cacheDir != "" && cacheDir != "off" {
		dirs = append(dirs, cacheDir)
	}
	dirs = append(dirs, "")
	for _, cd := range dirs {
		c := ui2.ExistingSumCache(filepath.Dir(ctx.Src.JSONL), cd)
		if c == nil {
			continue
		}
		if r, n, ok := c.Normal(ctx.Src.Region, ctx.Src.Run); ok {
			o.Extras.Normal, o.Extras.NormalN, o.Extras.HasNormal = r, n, true
			return
		}
	}
}

// obsFlag: --obs-file ("" = the run's <stem>.obs.jsonl, "off" = none).
var obsFlag string

// obsFor: the observatory file followed for a run ("" = none).
func obsFor(journal string) string {
	switch obsFlag {
	case "off":
		return ""
	case "":
		return mon2.ObsPath(journal)
	}
	return obsFlag
}

// runList: the run list; Enter opens a run in dipmon v2, quitting it comes back.
func runList(dir string, uo ui.Options, o2 ui2.Options, mopt mon2.Options, usd floatFlag, noUSD, list, missing bool, screen string, ansiOut bool, nowF floatFlag) int {
	if f, err := os.Open(dir); err != nil {
		if os.IsPermission(err) {
			die("cannot read %s (the run files are root-only: sudo dipmon-v2 --view)", dir)
		}
		die("no %s here; pass --dir DIR", dir)
	} else {
		f.Close()
	}
	price := core.NewPrice(usd.v, !noUSD)
	cd := mopt.CacheDir
	e, _ := ui2.Explorer(dir, uo, price, cd)
	if cd == "off" {
		e.Cache = nil
	}
	if nowF.set {
		e.Fixed = nowF.v
	}
	e.Duty = uo.LoadDuty
	e.CacheOnly = !missing
	e.Scan()
	e.SeedCache()
	if list || screen != "" {
		e.ComputeAll()
		if list {
			fmt.Print(e.ListText())
			return 0
		}
		w, h, ok := parseSize(screen)
		if !ok {
			die("bad --screen %q (WxH)", screen)
		}
		fmt.Print(ui.ExplorerScreen(e, w, h, ansiOut))
		return 0
	}
	price.Start()
	for {
		path := ui.Explore(e)
		if path == "" {
			return 0
		}
		ctx := mon2.NewCtx(path, "", "", price, false, 3000)
		if !ctx.Src.Exists() {
			continue
		}
		L := mon2.NewLoader(ctx, mopt)
		oo := o2
		normal(ctx, &oo, mopt.CacheDir)
		oo.Side = o2.Side.ForRun(obsFor(path))
		oo.Side.WantRA = wantRA(L)
		if !ctx.Engine.Alive() && len(core.FindEngines()) > 0 { // an older run, opened next to a live engine: slowly
			oo.LoadDuty = max(oo.LoadDuty, 3)
		}
		oo.Loaded = func() { e.Learn(path, ctx) }
		ui2.Run(ctx, L, oo)
	}
}
