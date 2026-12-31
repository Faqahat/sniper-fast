package core

// The page cache of what this monitor reads belongs to the engine on a small server: a journal of 1.8 GB read through the
// cache pushes the engine's own pages out. With DropCache a Tail tells the kernel, a few MB behind its reader, that the
// pages it has read are not needed (posix_fadvise DONTNEED). It stays DropLag behind: the newest pages are the engine's own
// fresh writes, still to be written to the disk, and asking to drop those would start their write early.

import (
	"os"
	"runtime"
	"syscall"
)

const (
	dropLag  = 4 << 20 // the newest bytes left alone
	dropStep = 4 << 20 // one call for at least this much
)

// Fadvise hands p[from, to) of an open file back to the kernel (best effort; whole pages only).
func Fadvise(f *os.File, from, to int64) {
	const sysFadvise64, dontNeed = 221, 4 // x86_64
	if runtime.GOOS != "linux" || runtime.GOARCH != "amd64" || to <= from {
		return
	}
	_, _, _ = syscall.Syscall6(sysFadvise64, f.Fd(), uintptr(from), uintptr(to-from), dontNeed, 0, 0)
}

func (t *Tail) drop(f *os.File) {
	if !t.DropCache {
		return
	}
	if t.dropped > t.Off { // (the file started over)
		t.dropped = 0
	}
	to := t.Off
	if t.Size-t.Off < dropLag { // near the end: leave the newest bytes
		to = t.Size - dropLag
	}
	if to = to &^ 4095; to-t.dropped >= dropStep {
		Fadvise(f, t.dropped, to)
		t.dropped = to
	}
}
