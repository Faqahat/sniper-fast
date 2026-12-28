#!/usr/bin/env python3
"""dip114: SELLER 3's frozen fit (the study's last.py: boost<day>.pkl) and the forecast below it (dip113's BFM1 file of sellerfix's model<day>.pkl) -> ONE file for the engine (src/seller3.rs), checked against the pickle.
   sl3_export.py BOOST.pkl ST1.bfm1 NAME SLOT OUT.sl3m         SLOT = the last slot of the tape it was taught up to"""
import sys, json, pickle, struct, hashlib, re, os, numpy as np
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '../src/buyers.rs')).read(); names = re.findall(r'"([^"]+)"', src.split('pub const NAMES')[1].split('= [')[1].split('];')[0]); assert len(names) == 78
T = ['c49a', 'c49b', 'c98a', 'c98b', 'm98a', 'm98b']; ND = np.dtype([('v', '<f8'), ('cut', '<f8'), ('f', '<u2'), ('l', '<u2'), ('r', '<u2'), ('fl', '<u2')])
def forest(G):
    first = []; body = []; n = 0
    for it in G._predictors:
        assert len(it) == 1; q = it[0].nodes; assert not q['is_categorical'].any(); leaf = q['is_leaf'].astype(bool); w = np.arange(len(q)); assert (leaf | ((q['left'] > w) & (q['right'] > w))).all(); first.append(n); n += len(q); o = np.zeros(len(q), ND)
        o['v'] = np.where(leaf, q['value'], 0); o['cut'] = np.where(leaf, 0, q['num_threshold']); o['f'] = np.where(leaf, 0, q['feature_idx']); o['l'] = np.where(leaf, 0, q['left']); o['r'] = np.where(leaf, 0, q['right']); o['fl'] = leaf * 1 + (~leaf & (q['missing_go_to_left'] != 0)) * 2; body.append(o)
    b = np.asarray(G._baseline_prediction, 'f8').ravel(); assert len(b) == 1; return dict(base=float(b[0]), trees=len(first), nodes=n), np.array(first, '<u4'), np.concatenate(body)
def raw(j, first, n, x):
    s = np.full(len(x), j['base'])
    for a in first:
        i = np.full(len(x), a, np.int64)
        while True:
            q = n[i]; go = (q['fl'] & 1) == 0
            if not go.any(): break
            y = x[np.arange(len(x)), q['f']]; i = np.where(go, a + np.where(np.where(np.isnan(y), (q['fl'] & 2) != 0, y <= q['cut']), q['l'], q['r']), i)
        s += n[i]['v']
    return s
p, st1, name, slot, out = sys.argv[1:6]; Z = pickle.load(open(p, 'rb')); S = open(st1, 'rb').read(); assert S[:4] == b'BFM1'; h1 = json.loads(S[12:12 + struct.unpack('<I', S[8:12])[0]])
assert h1['slot'] == int(slot) and str(h1['upto']) == str(Z['upto']), ('st1_V is of another day', h1['upto'], Z['upto'])
assert all(len(Z['M'][t]) == 2 for t in T) and len(Z['m']) == len(Z['sd']) == 9 and all(len(Z['B'][k]) == 10 for k in ('c49', 'c98'))
A = [a for t in T for a in Z['M'][t]]; F = [forest(a) for a in A]; g = np.random.default_rng(5)
th = [np.concatenate([n['cut'][((n['fl'] & 1) == 0) & (n['f'] == k)] for _, _, n in F] + [np.zeros(1)]) for k in range(83)]; x = np.stack([g.choice(t, 20000) + g.choice([0, 1e-3, -1e-3, 5], 20000) for t in th], 1).astype('f4'); x[g.random(x.shape) < .03] = np.nan
for a, (j, f, n) in zip(A, F): d = np.abs(raw(j, f, n, x.astype(float)) - a.predict(x)).max(); assert d == 0, d
H = json.dumps(dict(name=name, inputs=names + ['sc', 'ss', 'limit', 'share', 'lead'], targets=T, forests=[j for j, _, _ in F], line=dict(m=np.asarray(Z['m'], float).tolist(), sd=np.asarray(Z['sd'], float).tolist(), c49=np.asarray(Z['B']['c49'], float).tolist(), c98=np.asarray(Z['B']['c98'], float).tolist()),
    st1_bytes=len(S), st1_sha256=hashlib.sha256(S).hexdigest(), upto=str(Z['upto']), slot=int(slot), pickle_sha256=hashlib.sha256(open(p, 'rb').read()).hexdigest())).encode()
b = b'SL3M\x01\0\0\0' + struct.pack('<I', len(H)) + H + b''.join(f.tobytes() + n.tobytes() for _, f, n in F) + S; open(out, 'wb').write(b)
print('OK model', out, hashlib.sha256(b).hexdigest(), len(b), 'taught up to', Z['upto'], 'forests', len(F), 'trees', sum(j['trees'] for j, _, _ in F), 'made rows equal')
