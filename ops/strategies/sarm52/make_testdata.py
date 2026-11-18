#!/usr/bin/env python3
"""dip52-sarm step 3: pack sarm_re.py's outputs for the Rust side.
  engine_port/out/parity_250k.bin         every sampled scored row ("SARMROW1": u32 n, n x 40 f32, n x f64 sklearn score, n x u8 gate)
  <repo>/testdata/sarm52/parity_20k.binz    the first 20,000 of them (the in-repo test)
  <repo>/testdata/sarm52/fixture_small.binz the small tape fixture (7 mints), zstd
usage: make_testdata.py"""
import os, json, struct, subprocess
import numpy as np
O = '/home/it/sniper-studies/sniper-sarm-shadow/engine_port/out/'
TD = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..', 'testdata', 'sarm52'); os.makedirs(TD, exist_ok=True)
meta = json.load(open(O + 'parity_meta.json')); n = meta['n']
X = np.fromfile(O + 'parity_X.f32', '<f4').reshape(n, 40); p = np.fromfile(O + 'parity_pred.f64', '<f8'); g = np.fromfile(O + 'parity_gate.u8', np.uint8)
def rows(path, k):
    with open(path, 'wb') as f:
        f.write(b'SARMROW1'); f.write(struct.pack('<I', k)); f.write(X[:k].tobytes()); f.write(p[:k].tobytes()); f.write(g[:k].tobytes())
rows(O + 'parity_250k.bin', n)
# the in-repo sample: a seeded random 20,000 of the sampled rows
ix = np.sort(np.random.default_rng(7).choice(n, 20000, replace=False))
with open(O + 'parity_20k.bin', 'wb') as f:
    f.write(b'SARMROW1'); f.write(struct.pack('<I', len(ix))); f.write(X[ix].tobytes()); f.write(p[ix].tobytes()); f.write(g[ix].tobytes())
for src, dst in ((O + 'parity_20k.bin', TD + '/parity_20k.binz'), (O + 'fixture_small.bin', TD + '/fixture_small.binz')):
    subprocess.check_call(['zstd', '-19', '-q', '-f', src, '-o', dst])
    print(dst, os.path.getsize(src), '->', os.path.getsize(dst))
print('rows', n, 'armed th30 in all', int(((p >= 30) & (g > 0)).sum()), 'in the 20k', int(((p[ix] >= 30) & (g[ix] > 0)).sum()), 'rows with a NaN input', int(np.isnan(X).any(1).sum()))
