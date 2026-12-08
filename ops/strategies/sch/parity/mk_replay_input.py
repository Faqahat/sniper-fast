"""mk_replay_input.py EXT_DIR RUN OUT: the engine replay's input from extract2's trades.bin / keys.bin (EXT_DIR) and the run's launches.jsonl:
every executed pump bonding-curve trade (venue 0, tx ok, curve state present: the AMS executed feed's TradeEvents) and every create, in chain
order (slot, tx index, event order; a create before its tx's trades). Binary: b"SCHR1\\0\\0\\0", n_keys u64, n_rec u64, the keys (32 bytes each),
then the records (RD below, 80 bytes). kind 0 trade / 1 create / 2 create of a Mayhem launch; create: mint, user = signer, aux = creator."""
import sys, json, numpy as np
A58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
TD = np.dtype([('s', '<u4'), ('i', '<u4'), ('bt', '<u4'), ('mint', '<u8'), ('user', '<u8'), ('payer', '<u8'), ('sol', '<u8'), ('tok', '<u8'), ('x', '<u8'),
               ('y', '<u8'), ('qa', '<u8'), ('fee', '<u4'), ('cup', '<u4'), ('tip', '<u4'), ('sdp', '<i8'), ('j', 'u1'), ('buy', 'u1'), ('venue', 'u1'), ('flags', 'u1')])
RD = np.dtype([('s', '<u8'), ('i', '<u4'), ('j', '<i4'), ('kind', 'u1'), ('buy', 'u1'), ('pad', '<u2'), ('bt', '<u4'), ('mint', '<u4'), ('user', '<u4'), ('aux', '<u4'),
               ('pad3', '<u4'), ('sol', '<u8'), ('tok', '<u8'), ('vsol', '<u8'), ('vtok', '<u8'), ('pad2', '<u8')])
assert RD.itemsize == 80, RD.itemsize
def b58dec(s):
    n = 0
    for c in s: n = n * 58 + A58.index(c)
    return n.to_bytes(32, 'big')

def main():
    ext, run, out = sys.argv[1:4]
    keys = np.fromfile(f'{ext}/keys.bin', dtype=np.uint8).reshape(-1, 32)
    la = []; seen = set()
    for l in open(f'/data/tapes/collect/{run}/launches.jsonl'):
        try: d = json.loads(l)
        except Exception: continue
        # every launch record, a failed create's too (the study's prep takes them all; a token whose successful create the recorder
        # missed is followed from its recorded attempt), one per mint
        if d.get('slot') is None or d.get('mint') in seen: continue
        seen.add(d.get('mint')); la.append(d)
    extra = []
    for d in la:
        for k in ('mint', 'creator', 'user'):
            if d.get(k): extra.append(b58dec(d[k]))
    ek = np.frombuffer(b''.join(extra), dtype=np.uint8).reshape(-1, 32) if extra else np.zeros((0, 32), np.uint8)
    allk = np.unique(np.concatenate([keys, ek]), axis=0)
    kh = allk[:, :8].copy().view('<u8').ravel()
    o = np.argsort(kh, kind='stable'); khs = kh[o]
    def idx(h):
        j = np.searchsorted(khs, h); j[j >= len(khs)] = 0
        bad = khs[j] != h
        if bad.any(): raise SystemExit(f'{int(bad.sum())} hashes without a key')
        return o[j].astype(np.uint32)
    T = np.fromfile(f'{ext}/trades.bin', dtype=TD)
    T = T[(T['venue'] == 0) & (T['flags'] & 1 == 0) & (T['x'] > 0)]
    n = len(T)
    R = np.zeros(n + len(la), dtype=RD)
    R['s'][:n] = T['s']; R['i'][:n] = T['i']; R['j'][:n] = T['j'].astype(np.int32); R['kind'][:n] = 0; R['buy'][:n] = T['buy']; R['bt'][:n] = T['bt']
    R['mint'][:n] = idx(T['mint']); R['user'][:n] = idx(T['user']); R['sol'][:n] = T['sol']; R['tok'][:n] = T['tok']; R['vsol'][:n] = T['x']; R['vtok'][:n] = T['y']
    del T
    h = lambda s: int.from_bytes(b58dec(s)[:8], 'little')
    for q, d in enumerate(la):
        r = R[n + q]
        mh = 'InitializeMayhemState' in (d.get('ixn') or [])
        r['s'] = d['slot']; r['i'] = d.get('idx') or 0; r['j'] = -1; r['kind'] = 2 if mh else 1; r['bt'] = d.get('bt') or 0
        r['mint'] = idx(np.array([h(d['mint'])], np.uint64))[0]; r['user'] = idx(np.array([h(d['user'])], np.uint64))[0]
        r['aux'] = idx(np.array([h(d['creator'] or d['user'])], np.uint64))[0]
        R[n + q] = r
    R = R[np.lexsort((R['j'], R['i'], R['s']))]
    with open(out, 'wb') as f:
        f.write(b'SCHR1\0\0\0'); f.write(np.array([len(allk), len(R)], '<u8').tobytes()); f.write(allk.tobytes()); f.write(R.tobytes())
    print(run, 'keys', len(allk), 'trades', n, 'creates', len(la), 'slots', int(R['s'].min()), int(R['s'].max()), flush=True)

if __name__ == '__main__':
    main()
