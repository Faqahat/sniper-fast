#!/usr/bin/env python3
"""dip115: the places the pools' RECORD MAKER uses (goal15 pg_y.cpp: pat.npz "now_*", not thinned, tries of slot S only) -> src/mk2_tables/places_pool.bin (src/markhor_pools.rs `Pats`).   mk2_places_pool.py PAT.npz OUT.bin
b"MK2N\\x01\\0\\0\\0", u32 length of the JSON head, the head, then BAM / Harmonic / Jito / rest: 240 times u8 tries and their parts of the block (f64), in the order of the set"""
import sys, json, struct, hashlib, numpy as np
z = np.load(sys.argv[1]); H = json.dumps(dict(patterns=240, from_sha256=hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest())).encode(); d = b'MK2N\x01\0\0\0' + struct.pack('<I', len(H)) + H
for l in range(4):
    O, F, C = z[f'now_{l}_o'], z[f'now_{l}_f'], z[f'now_{l}_c']; assert len(C) == 240
    for q in range(240): x = np.array([F[q, j] for j in range(C[q]) if O[q, j] == 0], '<f8'); d += bytes([len(x)]) + x.tobytes()
open(sys.argv[2], 'wb').write(d); print(len(d), hashlib.sha256(d).hexdigest())
