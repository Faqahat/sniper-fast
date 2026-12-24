#!/usr/bin/env python3
# python3 test_botdepth2_list.py  (small made-up tapes in the folder given by TMPDIR)
import os, sys, json, tempfile, subprocess, numpy as np
H = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, H); import botdepth2_list as B
def key(i): return int(i).to_bytes(4, 'big') + b'\x4c' * 28
def rows(l):
    a = np.zeros(len(l), dtype=B.T)
    for r, (s, i, m, u, buy, sol, tok) in zip(a, l): r['s'], r['i'], r['mint'], r['user'], r['flags'], r['sol'], r['tok'] = s, i, m, u, buy, sol, tok
    return a
def bot(l, u, n, m0, late=0, dumper=1, sell=1.0, share=1):
    for k in range(n):
        m, s = m0 + k, 1000 + 20 * k; l += [(s, 1, m, dumper, 0, int(sell * 1e9), 5 * 10**12), (s + late, 2, m, u, 1, 10**8, 10**9), (s + 5, 1, m, u, 0, 10**8, 10**9)]
        for x in range(share - 1): l += [(s + 9, 3 + x, m, u, 1, 10**7, 10**6), (s + 10, 3 + x, m, u, 0, 10**7, 10**6)]
def test_bar():
    l = [(1, 1, 900, 0, 1, 1, 1), (400_001, 1, 900, 0, 1, 1, 1)]
    bot(l, 10, 15, 1000); bot(l, 11, 14, 2000); bot(l, 12, 15, 3000, late=2); bot(l, 13, 15, 4000, late=3); bot(l, 14, 15, 5000, sell=.5); bot(l, 15, 15, 6000, share=5); bot(l, 16, 15, 7000, share=6); bot(l, 17, 15, 8000, dumper=17)
    np.random.default_rng(1).shuffle(l); got = set(B.loose(rows(l), 20).tolist())
    assert got == {10, 12, 15}, got    # 14 trips; 3 slots late; a small sell; dip buys 17 %; its own dump: not on it
def test_check():
    ws = set(key(i) for i in range(5000)) | {B.dec(B.HAQQ)}; days = [(f'd{i}', 900, 400_000) for i in range(14)]; own = {B.dec(w) for w in B.OWN}; ok = lambda **k: B.check(**{**dict(ws=ws, days=days, prev=set(), own=own, newest_ok=True), **k})
    assert ok() == [] and ok(prev=ws) == []
    assert ok(ws=ws | {B.dec('bwamJzztZsepfkteWRChggmXuiiCQvpLqPietdNfSXa')}) == [], 'bwam is allowed'
    for k, w in [(dict(ws=set(list(ws)[:2000]) | {B.dec(B.HAQQ)}), 'wallets (allowed'), (dict(ws=ws - {B.dec(B.HAQQ)}), 'haqq'), (dict(days=days[:11]), 'full tape days'), (dict(days=days[:-1] + [('d', 100, 400_000)]), 'pass the bar'), (dict(newest_ok=False), 'daily.sh'),
                 (dict(prev=set(key(i) for i in range(4000, 9000))), 'still on it'), (dict(ws=ws | {B.dec(B.OWN[0])}), 'OUR OWN')]:
        r = ok(**k); assert len(r) == 1 and w in r[0], (w, r)
def test_run():
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(d + '/tr'); [os.makedirs(f'{d}/tapes/run_202601{i:02d}_0000') for i in range(1, 16)]
        U = [B.dec(B.HAQQ), B.dec(B.OWN[1]), B.dec('bwamJzztZsepfkteWRChggmXuiiCQvpLqPietdNfSXa')] + [key(i) for i in range(2997)]
        for i in range(1, 16):                         # tape 15 is the open one: a wallet that is only there must not be on the list
            l = [(i * 500_000 + 1, 1, 0, 0, 1, 1, 1), (i * 500_000 + 400_001, 1, 0, 0, 1, 1, 1)]; us = [0, 1, 2] + list(range(3 + (i - 1) * 200, min(3 + (i - 1) * 200 + 400, 3000))); us = [3001] if i == 15 else us
            for n, u in enumerate(us):
                for k in range(15): m, s = 10_000 + n * 20 + k, i * 500_000 + 100 + 30 * k; l += [(s, 1, m, 3000, 0, 2 * 10**9, 1), (s, 2, m, u, 1, 10**8, 10**9), (s + 5, 1, m, u, 0, 10**8, 10**9)]
            p = f'{d}/tr/run_202601{i:02d}_0000'; rows(l).tofile(p + '.tr.bin'); np.frombuffer(b''.join(U + [key(9999), key(8888)]), np.uint8).tofile(p + '.keys.bin')
        o = d + '/out/l.json'; run = lambda *x: subprocess.run([sys.executable, H + '/botdepth2_list.py', '--out', o, '--tapes', d + '/tapes/', '--stores', d + '/tr/', '--cache', d + '/c/', *x], capture_output=True, text=True)
        r = run('--dry'); assert r.returncode == 0 and not os.path.exists(o), r.stdout + r.stderr
        r = run(); assert r.returncode == 0, r.stdout + r.stderr
        j = json.load(open(o)); w = set(j['wallets']); assert B.HAQQ in w and 'bwamJzztZsepfkteWRChggmXuiiCQvpLqPietdNfSXa' in w and B.OWN[1] not in w and B.enc(key(8888)) not in w, 'our own is out, the open tape does not count'
        assert j['to_slot'] == 14 * 500_000 + 400_001 and len(j['days']) == 14 and len(w) == len(j['wallets']) and 2500 <= len(w) <= 3000, (j['to_slot'], len(w))
        own = d + '/own.txt'; open(own, 'w').write(B.enc(key(5)) + '\n'); r = run('--own', own); assert r.returncode == 0 and B.enc(key(5)) not in json.load(open(o))['wallets']
        old = open(o).read(); os.remove(d + '/tr/run_20260114_0000.tr.bin'); r = run(); assert r.returncode == 1 and 'REFUSED' in r.stdout and 'daily.sh' in r.stdout and open(o).read() == old, r.stdout
for f in (test_bar, test_check, test_run): f(); print(f.__name__, 'ok')
