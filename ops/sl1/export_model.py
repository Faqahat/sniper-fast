#!/usr/bin/env python3
"""dip100 SELLER (sl1): agent YOUNG's frozen model (two scikit-learn boosted-tree models, 143 inputs) -> the flat file the engine reads
(src/seller_model.rs), and rows with scikit-learn's own answers to check the Rust walker with.
  export_model.py model PICKLE OUT.bin
  export_model.py n89   PICKLE OUT.bin      (agent N89's frozen.pkl: tree_M49)
  export_model.py rows  PICKLE OUT.rows N [UX_RUN.f32 ...]     (N random + damaged rows from the study's own input tables, 156 inputs a row)
The pickle is only read. FILE: b"SL1M\\x01\\0\\0\\0", u32 length of the JSON head, the head {name, source_sha256, train, names, models: [{kind,
base, trees}]}, then per model per tree: u32 nodes, and per node: f64 threshold (leaf: its value), u16 input, u16 left, u16 right, u16 flags (1 leaf, 2 a
missing value goes left). All little endian."""
import sys, json, struct, hashlib, pickle
import numpy as np

def load(p):
    b = open(p, 'rb').read()
    return pickle.loads(b), hashlib.sha256(b).hexdigest()

def trees(m):
    assert m._preprocessor is None and m.is_categorical_ is None
    out = []
    for it in m._predictors:
        assert len(it) == 1
        n = it[0].nodes
        assert not n['is_categorical'].any() and len(n) < 65535
        out.append(n)
    return out

def model(src, dst):
    m, sha = load(src)
    reg = m['reg'][0]; assert len(m['reg']) == 1 and list(m['clf'].classes_) == [0., 1.]
    parts = [('sigmoid', m['clf']), ('identity', reg)]
    nm = len(m['names'])
    assert all(x.n_features_in_ == nm for _, x in parts)
    head = dict(name='YOUNG_norec', source_sha256=sha, train=[m['train'][0], m['train'][-1], len(m['train'])], names=m['names'],
                models=[dict(kind=k, base=float(np.asarray(x._baseline_prediction).ravel()[0]), trees=len(x._predictors)) for k, x in parts])
    h = json.dumps(head).encode()
    b = bytearray(b'SL1M\x01\0\0\0' + struct.pack('<I', len(h)) + h)
    for _, x in parts:
        for n in trees(x):
            b += struct.pack('<I', len(n))
            for r in n:
                leaf = bool(r['is_leaf'])
                b += struct.pack('<dHHHH', float(r['value'] if leaf else r['num_threshold']), 0 if leaf else int(r['feature_idx']), 0 if leaf else int(r['left']),
                                 0 if leaf else int(r['right']), int(leaf) | (2 if r['missing_go_to_left'] else 0))
    open(dst, 'wb').write(b)
    print(dst, len(b), 'bytes, sha256', hashlib.sha256(b).hexdigest(), 'from', sha)

N89_V = ('bag pdrop since lastbuy nsell pnl hold0 cost v age b1 b3 b10 b30 b100 s1 s3 s10 s30 s100 n1 n3 n10 n30 n100 rmax r10 r30 r100 big v0 '
         'recn recv recf try_t2 wal_t2 try_t3 wal_t3 try_t10 wal_t10').split()
def n89(src, dst):
    m, sha = load(src)
    parts = [('sigmoid', m['H'], 1.), ('identity', m['V']['tree_M49'], 1000.)]; names = N89_V + ['hk', 'nh', 'nr']
    assert [x.n_features_in_ for _, x, _ in parts] == [len(names), len(N89_V)] and list(m['H'].classes_) == [False, True]
    head = dict(name='N89_tree_M49', source_sha256=sha, train=['run_20261209_2300', 'run_20261221_0400', 12], names=names,
                models=[dict(kind=k, base=float(np.asarray(x._baseline_prediction).ravel()[0]), trees=len(x._predictors), div=d) for k, x, d in parts])
    h = json.dumps(head).encode()
    b = bytearray(b'SL1M\x01\0\0\0' + struct.pack('<I', len(h)) + h)
    for _, x, _ in parts:
        for n in trees(x):
            b += struct.pack('<I', len(n))
            for r in n:
                leaf = bool(r['is_leaf'])
                b += struct.pack('<dHHHH', float(r['value'] if leaf else r['num_threshold']), 0 if leaf else int(r['feature_idx']), 0 if leaf else int(r['left']),
                                 0 if leaf else int(r['right']), int(leaf) | (2 if r['missing_go_to_left'] else 0))
    open(dst, 'wb').write(b)
    print(dst, len(b), 'bytes, sha256', hashlib.sha256(b).hexdigest(), 'from', sha)

def rows(src, dst, n, tables):
    m, sha = load(src)
    rng = np.random.default_rng(7)
    un = open('/data/tapes/program-1224/onearm/young/tab2/unames.txt').read().split()
    kp = [un.index(x) for x in m['names']]
    X = []
    for t in tables:
        x = np.memmap(t, dtype='<f4', mode='r').reshape(-1, len(un))
        X.append(np.array(x[np.sort(rng.choice(len(x), n // max(len(tables), 1), replace=False))])[:, kp])
    X = np.concatenate(X)
    k = len(X)
    # a third as they are; a third with inputs swapped between rows; a third with random holes (NaN) and exact thresholds / infinities put in
    b = X.copy(); c = X.copy()
    for j in range(X.shape[1]): b[:, j] = b[rng.permutation(k), j]
    c[rng.random(c.shape) < .15] = np.nan
    thr = {}
    for z in (m['clf'], m['reg'][0]):
        for nd in trees(z):
            for r in nd[nd['is_leaf'] == 0]: thr.setdefault(int(r['feature_idx']), []).append(r['num_threshold'])
    for j, v in thr.items():
        w = rng.random(k) < .1; c[w, j] = rng.choice(np.array(v), w.sum()).astype('f4')
    w = rng.random(c.shape); c[w < .002] = np.inf; c[w > .998] = -np.inf
    # scikit-learn refuses infinities at its door: asked for past the door (the same compiled walker)
    A = np.concatenate([X, b, c]).astype('<f4'); D = A.astype('f8')
    def raw(z):
        o = np.full(len(D), float(np.asarray(z._baseline_prediction).ravel()[0]))
        from sklearn.ensemble._hist_gradient_boosting.common import X_BITSET_INNER_DTYPE  # noqa: the version check
        kc, fm = np.zeros((0, 8), X_BITSET_INNER_DTYPE), np.zeros(D.shape[1], np.uint32)
        for it in z._predictors: o += it[0].predict(D, kc, fm, 4)
        return o
    r0, r1 = raw(m['clf']), raw(m['reg'][0])
    f = np.isfinite(D) | np.isnan(D); f = f.all(1)
    p = m['clf'].predict_proba(A[f])[:, 1]; v = m['reg'][0].predict(A[f])
    from scipy.special import expit
    assert np.array_equal(expit(r0[f]), p) and np.array_equal(r1[f], v), 'the raw walk is not predict()'
    with open(dst, 'wb') as o:
        o.write(b'SL1R' + struct.pack('<II', len(A), A.shape[1])); o.write(A.tobytes()); o.write(np.stack([expit(r0), r1], 1).astype('<f8').tobytes())
    print(dst, len(A), 'rows', 'finite', int(f.sum()), 'score range', float((expit(r0) * r1).min()), float((expit(r0) * r1).max()), 'over 1.89e-4:', int((expit(r0) * r1 > 1.89e-4).sum()))

if __name__ == '__main__':
    if sys.argv[1] == 'model': model(sys.argv[2], sys.argv[3])
    elif sys.argv[1] == 'n89': n89(sys.argv[2], sys.argv[3])
    else: rows(sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5:])
