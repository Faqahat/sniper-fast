#!/usr/bin/env python3
"""dip115: where MARKHOR 2's tries land -> src/mk2_tables/places.bin (src/markhor.rs reads it).   mk2_places.py PAT.npz SL3_PLACES.bin OUT.bin
Set "all" (the study TENADAY, tn.py pats('measured'), word for word): the 240 real sets of 8 tries by kind of leader, thinned / thickened by 1.15 .6 .8 .6, tries of slot S only.
Set "left": the same patterns, each keeping the part of its tries that left in dip114's dry run of 13 tries (its places.bin says the parts), by lot. MODELLED.
b"MK2P\\x01\\0\\0\\0", u32 length of the JSON head, the head, then for all / left, BAM / Harmonic / Jito / rest: 240 x u8 tries, every try's part of its block (f64)"""
import sys, json, hashlib, struct, numpy as np
PAT, S3, OUT = sys.argv[1:4]; NP = 240; W = (1.15, .6, .8, .6); h = lambda p: hashlib.sha256(open(p, 'rb').read()).hexdigest()
def dens(P, f, seed=3):
    PO, PF, PC = P; n = len(PC); rng = np.random.default_rng(seed); rows = []
    for z in range(n):
        x = [(PO[z, k], PF[z, k]) for k in range(PC[z])]; g = f - 1
        while g > 1e-9: y = rng.integers(n); x += [(PO[y, k], PF[y, k]) for k in range(PC[y]) if rng.random() < min(g, 1)]; g -= 1
        rows.append(sorted(x))
    M = max(map(len, rows)); A = np.full((n, M), 9, np.int64); B = np.zeros((n, M)); C = np.array([len(x) for x in rows], np.int64)
    for q, x in enumerate(rows):
        for k, (o, v) in enumerate(x): A[q, k] = o; B[q, k] = v
    return A, B, C
def thin(p, f, seed=3):
    if f == 1: return p
    if f > 1: return dens(p, f)
    O, F, C = p; rng = np.random.default_rng(seed); O2 = np.full_like(O, 9); F2 = np.zeros_like(F); C2 = np.zeros_like(C)
    for z in range(len(C)): x = C[z] * f; m = int(x) + (rng.random() < x - int(x)); k = np.sort(rng.permutation(C[z])[:m]); O2[z, :len(k)] = O[z, k]; F2[z, :len(k)] = F[z, k]; C2[z] = len(k)
    return O2, F2, C2
z = np.load(PAT); A = []
for l in range(4): O, F, C = thin((z[f'now_{l}_o'], z[f'now_{l}_f'], z[f'now_{l}_c']), W[l]); A.append([np.array(sorted(F[q, j] for j in range(C[q]) if O[q, j] == 0)[:24], '<f8') for q in range(NP)])
b = open(S3, 'rb').read(); assert b[:8] == b'SL3P\x01\0\0\0'; left = json.loads(b[12:12 + struct.unpack('<I', b[8:12])[0]])['left']; g = np.random.default_rng(13)
B = [[x[g.random(len(x)) < left[l]] for x in A[l]] for l in range(4)]
H = json.dumps(dict(sets=['all', 'left'], patterns=NP, left=left, thinned=W, from_sha256=dict(pat=h(PAT), sl3_places=h(S3)))).encode(); d = b'MK2P\x01\0\0\0' + struct.pack('<I', len(H)) + H
for S in (A, B):
    for l in range(4): d += bytes(len(x) for x in S[l]) + b''.join(x.astype('<f8').tobytes() for x in S[l])
open(OUT, 'wb').write(d); print(len(d), hashlib.sha256(d).hexdigest()); print('part that leaves', np.round(left, 3)); print('tries in S: all', [round(float(np.mean([len(x) for x in y])), 2) for y in A], 'left', [round(float(np.mean([len(x) for x in y])), 2) for y in B])
