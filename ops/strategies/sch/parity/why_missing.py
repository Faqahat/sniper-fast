"""why_missing.py TAPE RUN MINT58...: for each mint: in the compact tape? rows, Mayhem launch?, weird (constant-product) flag, fake (prep's buy > 20 SOL under 35 vSOL) in the raw trades"""
import sys, json, numpy as np
sys.path.insert(0, '/home/it/sniper-studies/sniper-newarm-1207/src')
from common import load_day, mayhem_mints, h64
from scan import weird_mints
tape, run = sys.argv[1], sys.argv[2]
d = load_day(tape, cols=('mint', 'venue', 'qr', 'br', 's', 'user', 'buy', 'tok', 'ubal'))
mh = set(int(x) for x in mayhem_mints(run))
for m58 in sys.argv[3:]:
    m = np.uint64(h64(m58)); sel = d['mint'] == m
    if not sel.any(): print(m58[:10], 'NOT in the compact tape (prep dropped it: fake mint / failed rows)', 'mayhem' if int(m) in mh else ''); continue
    idx = np.where(sel)[0]
    w = weird_mints(d['mint'][idx], d['venue'][idx], d['qr'][idx].astype(np.float64), d['br'][idx].astype(np.float64))
    print(m58[:10], 'rows', len(idx), 'mayhem' if int(m) in mh else 'not mayhem', 'WEIRD (non constant-product)' if w.any() else 'standard', 'first vsol', float(d['qr'][idx[0]]))
