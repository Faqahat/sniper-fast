"""x_pack.py <run>: compact one extracted run (.tr.bin/.fl.bin/.keys.bin) into a compressed column store <run>.npz, then delete the .bin files.
Rows are sorted by (mint id, s, i, j). Pool rows without a resolved base mint get it from other rows of the same pool."""
import sys, os, numpy as np
sys.path.insert(0, os.path.dirname(__file__))
from xadt import RD, FD
X = os.environ.get('XDIR', '/home/it/sniper-data/dip72-probe/x/')
r = sys.argv[1]
R = np.fromfile(X + r + '.tr.bin', RD); Fl = np.fromfile(X + r + '.fl.bin', FD); K = np.fromfile(X + r + '.keys.bin', '<u8')
# pool -> mint from rows that resolved it
p = R['venue'] == 1
ok = p & (R['mint'] != 0xFFFFFFFF)
pm = {}
for a, b in zip(R['pool'][ok], R['mint'][ok]): pm.setdefault(int(a), int(b))
bad = np.flatnonzero(p & (R['mint'] == 0xFFFFFFFF))
fix = np.array([pm.get(int(x), 0xFFFFFFFF) for x in R['pool'][bad]], np.uint32)
R['mint'][bad] = fix
nres = int((fix == 0xFFFFFFFF).sum())
R = R[R['mint'] != 0xFFFFFFFF]
o = np.lexsort((R['j'], R['i'], R['s'], R['mint'])); R = R[o]
cols = {n: R[n] for n in RD.names}
cols['cup3'] = np.where(R['cup'] == 0xFFFFFFFF, 65535, R['cup'] % 1000).astype(np.uint16)
np.savez_compressed(X + r + '.npz', keys=K, fl=Fl, **cols)
print(r, 'rows', len(R), 'pool rows unresolved dropped', nres, 'fails', len(Fl), 'MB', os.path.getsize(X + r + '.npz') >> 20, flush=True)
for e in ('.tr.bin', '.fl.bin', '.keys.bin'): os.remove(X + r + e)
