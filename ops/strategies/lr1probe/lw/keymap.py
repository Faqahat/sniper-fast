"""keymap.py: full base58 wallet keys for the pipeline's 8-byte key hashes (h64 = the first 8 bytes of the pubkey, little endian).
The decoded tape stores only the hash; the engine's wallet table needs the key. Every recorder run's tx signers (the buyer signs its pump buy)
are collected once per run (cached: DATA/keys/signers_<run>.npz, re-collected when the run's tape grew)."""
import os, sys, glob, subprocess, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lwx as X

A58 = X.A58
IDX = {c: i for i, c in enumerate(A58)}


def h64(a):
    n = 0
    for ch in a: n = n * 58 + IDX[ch]
    return int.from_bytes(n.to_bytes(32, 'big')[:8], 'little')


def signers_of(run, log=print):
    d = X.DATA + 'keys/'; os.makedirs(d, exist_ok=True)
    fn = d + 'signers_%s.npz' % run
    chunks = sorted(glob.glob(X.TAPE + run + '/txs/*.jsonl.gz'))
    if os.path.exists(fn):
        z = np.load(fn, allow_pickle=True)
        if int(z['chunks']) == len(chunks): return z['h'], z['k']
    seen = set()
    # 6 chunks at a time (zcat | grep), the unique signer lists merged here
    lst = X.DATA + 'keys/chunks_%s.txt' % run
    open(lst, 'w').write('\n'.join(chunks) + '\n')
    cmd = "xargs -a %s -P 6 -I{} sh -c 'zcat {} | grep -o \"\\\"signers\\\":\\[[^]]*\\]\" | sort -u' | sort -u" % lst
    p = subprocess.run(cmd, shell=True, capture_output=True)
    for ln in p.stdout.decode('ascii', 'replace').splitlines():
        for part in ln[11:].strip('[]').split(','):
            k = part.strip().strip('"')
            if 32 <= len(k) <= 44: seen.add(k)
    ks = sorted(seen)
    hs = np.array([h64(k) for k in ks], np.uint64)
    np.savez(fn, h=hs, k=np.array(ks, dtype=object), chunks=len(chunks))
    log('%s: %d signers' % (run, len(ks)))
    return hs, np.array(ks, dtype=object)


def b58enc(b):
    n = int.from_bytes(b, 'big'); out = ''
    while n: n, r = divmod(n, 58); out = A58[r] + out
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + out


def fullkeys_of(run, log=print):
    """every key (trade users incl. program-owned / PDA users, mints, pools, payers) of a run: the study's decoder copy xa_keys (xa.cpp + the
    full key table) -> (h64 array, 32-byte keys array); cached DATA/keys/full_<run>.npz (re-made when the tape grew)"""
    d = X.DATA + 'keys/'; os.makedirs(d, exist_ok=True)
    fn = d + 'full_%s.npz' % run
    chunks = len(glob.glob(X.TAPE + run + '/txs/*.jsonl.gz'))
    if os.path.exists(fn):
        z = np.load(fn)
        if int(z['chunks']) == chunks: return z['h'], z['k']
    pre = d + 'xk_' + run
    subprocess.run([os.path.join(os.path.dirname(os.path.abspath(__file__)), 'xa_keys'), X.TAPE + run, pre], check=True, stdout=subprocess.DEVNULL)
    h = np.fromfile(pre + '.keys.bin', '<u8'); k = np.fromfile(pre + '.keys32.bin', np.uint8).reshape(-1, 32)
    for e in ('.tr.bin', '.fl.bin', '.keys.bin', '.keys32.bin'):
        if os.path.exists(pre + e): os.remove(pre + e)
    ok = k.any(1)
    np.savez(fn, h=h[ok], k=k[ok], chunks=chunks)
    log('%s: %d full keys' % (run, int(ok.sum())))
    return h[ok], k[ok]


def resolve_full(hashes, runs, log=print):
    """hash -> base58 from the runs' full key tables (newest first); unresolved hashes are left out"""
    want = np.array(sorted(set(int(x) for x in hashes)), np.uint64)
    out = {}
    for r in sorted(runs, reverse=True):
        left = want[~np.isin(want, np.array(sorted(out), np.uint64))] if out else want
        if len(left) == 0: break
        h, k = fullkeys_of(r, log)
        m = np.isin(h, left)
        for hh, kk in zip(h[m], k[m]): out.setdefault(int(hh), b58enc(bytes(kk)))
    return out


def resolve(hashes, runs, log=print):
    """hash -> base58 for the wanted hashes from these runs' signers (newest first); unresolved hashes are left out"""
    want = set(int(x) for x in hashes)
    out = {}
    for r in sorted(runs, reverse=True):
        if not want - set(out): break
        hs, ks = signers_of(r, log)
        m = np.isin(hs, np.array(sorted(want - set(out)), np.uint64))
        for h, k in zip(hs[m], ks[m]): out[int(h)] = str(k)
    return out
