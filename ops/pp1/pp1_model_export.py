#!/usr/bin/env python3
# pp1_model_export.py <rm_s.pkl> <out.json> [rows.npz]: the frozen P32 model (3 sklearn HistGradientBoostingRegressor fits, 32 inputs, its
# threshold) as the JSON the engine loads (src/pool.rs Model; the trees in src/gbt.rs' format, every number also as its IEEE bits).
# rows.npz = a study table (rm/<run>_1.npz: "X"): 400 of its rows become the file's self test (the engine refuses the file unless every
# one comes out bit for bit). Offline only.
import sys, json, struct, hashlib, pickle
import numpy as np
SRC, OUT = sys.argv[1], sys.argv[2]
ROWS = sys.argv[3] if len(sys.argv) > 3 else None
FROZEN = '7ee85e35fadd32fd5dbf0f4ab215e9b40610c18f588d62fcc4f8e6a3fcd33f5b'
LN = ['t_r2', 't_r3', 't_r4', 't_r5', 't_r6', 't_c2', 't_c3', 't_c4', 't_c5', 't_c6', 't_sum5', 't_r20', 't_q2', 't_b', 't_dsl']
CORE = ['age', 'ncurve', 'lY', 'lmc', 'vol50', 'b10', 's10', 'b2', 's2', 'r5', 'r20', 'dd_max', 'ds_prev', 'side', 'imp', 'xhold', 'top5']
# the study's column numbers (15 record inputs, then feat.FN without hour / r_open)
COL = list(range(15)) + [15, 83, 17, 16, 75, 36, 42, 35, 41, 66, 67, 73, 23, 19, 20, 77, 80]
raw = open(SRC, 'rb').read(); sha = hashlib.sha256(raw).hexdigest()
if sha != FROZEN: sys.exit(f'{SRC}: sha256 {sha}, not the frozen {FROZEN}')
M, c_, th = pickle.loads(raw)
if list(c_) != COL: sys.exit(f'the model\'s columns are {list(c_)}')
bits = lambda x: struct.unpack('<Q', struct.pack('<d', float(x)))[0]
MAXF = float(np.finfo(np.float64).max)
def fin(x): return MAXF if x == np.inf else (-MAXF if x == -np.inf else float(x))
def tree(nd):
    lf = nd['is_leaf'].astype(int); assert not nd['is_categorical'].any()
    t = [0.0 if l else fin(x) for x, l in zip(nd['num_threshold'], lf)]; v = [float(x) if l else 0.0 for x, l in zip(nd['value'], lf)]
    return dict(f=[-1 if l else int(x) for x, l in zip(nd['feature_idx'], lf)], t=t, tb=[bits(x) for x in t], ml=[int(x) for x in nd['missing_go_to_left']],
                l=[0 if l else int(x) for x, l in zip(nd['left'], lf)], r=[0 if l else int(x) for x, l in zip(nd['right'], lf)], v=v, vb=[bits(x) for x in v], leaf=[int(x) for x in lf])
mem = []
for m in M:
    base = float(np.asarray(m._baseline_prediction).ravel()[0])
    mem.append(dict(base=base, base_bits=bits(base), trees=[tree(p[0].nodes) for p in m._predictors]))
j = dict(pp1_model=1, name='P32', src='rm_s.pkl', src_sha256=sha, features=LN + CORE, n_features=32, agg='mean', thr=float(th), thr_bits=bits(th), members=mem, selftest=[])
if ROWS:
    X = np.load(ROWS)['X'][:, COL]; rng = np.random.default_rng(1); s = np.mean([m.predict(X[:200000]) for m in M], 0)
    k = np.unique(np.r_[rng.integers(min(len(X), 200000), size=280), np.argsort(-s)[:60], np.argsort(np.abs(s - th))[:60]])
    x = X[k]; p = np.mean([m.predict(x) for m in M], 0)
    j['selftest'] = [dict(x=[None if np.isnan(v) else float(v) for v in row], raw=float(q), raw_bits=bits(q)) for row, q in zip(x, p)]
b = json.dumps(j, separators=(',', ':')).encode(); open(OUT, 'wb').write(b)
print(OUT, len(b), 'bytes, trees', [len(m['trees']) for m in mem], 'selftest rows', len(j['selftest']), 'thr', repr(float(th)), 'sha256', hashlib.sha256(b).hexdigest())
