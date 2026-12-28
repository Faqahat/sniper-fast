#!/usr/bin/env python3
"""dip114: where SELLER 3's 13 tries land -> src/sl3_tables/places.bin (src/seller3.rs reads it).   sl3_places.py BOOST_PAT.npz NOW_PAT.npz DRY_8.jsonl DRY_13.jsonl OUT.bin
Set "all" (the study BOOST10): slot S = pat.npz set M; slot S+1 = late.py's latepats(13, seed 7), made from our real late tries. MODELLED: 13 tries are drawn from the places of our 8.
Set "left": the same patterns with the tries that really leave: dip113's dry run of 13 tries (DRY) gives the number of tries of every coin-slot by kind of leader; each pattern gets one of these numbers and
keeps that part of its places, by lot, in S and in S+1 alike (dip113/tools/real_tries.py's way). The rest of the leaders: too few in the dry run, the share of today's 8 on BAM.
b"SL3P\\x01\\0\\0\\0", u32 length of the JSON head, the head, then for all / left, S / S+1, BAM / Harmonic / Jito / rest: 240 x u8 tries, every try's part of its block (f64)"""
import sys, json, hashlib, struct, collections, numpy as np
P, N, D8, D13, OUT = sys.argv[1:6]; K = 13; h = lambda p: hashlib.sha256(open(p, 'rb').read()).hexdigest()
z = np.load(P); M = [[z[f'M{l}F'][q, :z[f'M{l}C'][q]] for q in range(240)] for l in range(4)]
def latepats(K=13, seed=7):   # late.py, word for word but for the last step (lists, not a padded table)
    z = np.load(N); rg = np.random.default_rng(seed); R = []
    for l in range(4):
        o, f, c = [z[f'now_{l}_{x}'] for x in 'ofc']; A = [f[q, :c[q]][o[q, :c[q]] == 1] for q in range(240)]; pool = np.concatenate(A); k_ = K / 8; B = []
        for q in range(240): c_ = len(A[q]) * k_; m = int(c_) + (rg.random() < c_ - int(c_)); B.append(np.sort(np.r_[A[q], rg.choice(pool, max(0, m - len(A[q])))]))
        R.append(B)
    return R
L = latepats(); KIND = {'AgaveBam': 0, 'FireBAM': 0, 'HarmonicAgave': 1, 'HarmonicFiredancer': 1, 'JitoLabs': 2}
def dry(p):
    d = collections.defaultdict(lambda: [0, 3])
    for l in open(p):
        if '"presend_attempt"' not in l: continue
        r = json.loads(l); x = r.get('sl2')
        if r['ev'] == 'presend_attempt' and isinstance(x, dict) and 'for' in x: q = d[x['for'], x['acct']]; q[0] += 1; q[1] = KIND.get(r['client'], 3)
    return {k: np.array([n for n, y in d.values() if y == k]) for k in range(4)}
g = np.random.default_rng(13); a8, a13 = dry(D8), dry(D13); left = [[None] * 4, [None] * 4]; mean = []; ns = []
for l in range(4):
    s, k = (np.minimum(a8[0], 8), 8) if l == 3 or len(a13[l]) < 10 else (np.minimum(a13[l], K), K); t = g.permutation(np.resize(g.permutation(s), 240)) / k; mean.append(float(t.mean())); ns.append(len(s))
    for w, A in enumerate((M, L)): left[w][l] = [x[g.random(len(x)) < y] for x, y in zip(A[l], t)]
b = b''
for S in ((M, L), tuple(left)):
    for A in S:
        for l in range(4): b += bytes(len(x) for x in A[l]) + b''.join(np.asarray(x, '<f8').tobytes() for x in A[l])
H = json.dumps(dict(sets=['all', 'left'], tries=K, patterns=240, left=mean, coin_slots=ns, from_sha256=dict(pat=h(P), now=h(N), dry8=h(D8), dry13=h(D13)))).encode(); d = b'SL3P\x01\0\0\0' + struct.pack('<I', len(H)) + H + b
open(OUT, 'wb').write(d); print(len(d), hashlib.sha256(d).hexdigest()); print('part that leaves BAM / Harmonic / Jito / rest', np.round(mean, 3), 'coin-slots', ns)
for n, S in (('all', (M, L)), ('left', left)): print(n, 'tries in S', [round(float(np.mean([len(x) for x in A])), 2) for A in S[0]], 'in S+1', [round(float(np.mean([len(x) for x in A])), 2) for A in S[1]])
