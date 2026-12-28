#!/usr/bin/env python3
"""dip113: the study's landing places (pat.npz: sets A today 8 tries, C 8/20/20, E 14/26/26; 240 patterns a kind of leader) -> one flat file the notes read (src/sl2_tables/places.bin).
usage: sl2_places.py PAT.NPZ OUT.BIN
b"SL2P\\x01\\0\\0\\0", u32 length of the JSON head {sets, patterns, from_sha256}, the head, then per set and leader kind (BAM, Harmonic, Jito, rest): 240 x u8 tries, then every try's part of the block (f64)"""
import sys, json, hashlib, struct, numpy as np
src, out = sys.argv[1:3]
z = np.load(src); b = b''
for w in 'ACE':
    for l in range(4):
        f, c = z[f'{w}{l}F'], z[f'{w}{l}C']; assert len(c) == 240 and c.max() <= f.shape[1]
        b += c.astype('u1').tobytes() + b''.join(f[q, :c[q]].astype('<f8').tobytes() for q in range(240))
h = json.dumps(dict(sets=dict(A='8/8/8/8 as today', C='8/20/20/8', E='14/26/26/14'), patterns=240, from_sha256=hashlib.sha256(open(src, 'rb').read()).hexdigest())).encode()
d = b'SL2P\x01\0\0\0' + struct.pack('<I', len(h)) + h + b
open(out, 'wb').write(d); print(len(d), hashlib.sha256(d).hexdigest())
