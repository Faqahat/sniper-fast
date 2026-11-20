#!/usr/bin/env python3
"""dip55 MH1 LIVE: fetch LANDED buys / sells on Mayhem tokens (the two bots FMN / 8qt and ordinary users) for the instruction-builder
tests. READ-ONLY (getSignaturesForAddress, getTransaction), constant-k node only, <= 1 request / second, the token is never printed.
-> testdata/mh1/live_txs/<sig>.json (the node's getTransaction result, encoding json)
usage: mh1_fetch_txs.py [--per-bot 8] [--users 8]"""
import json, time, urllib.request, os, sys, argparse
TOK = open('/home/it/.config/sniper/ck_token').read().strip()
def _url():
    src = open('/home/it/sniper-studies/sniper-plan1110/w3qvu/rpc_nontape.py').read()
    i = src.index("U='") + 3
    return src[i:src.index("'", i)] + TOK
U = _url()
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../../testdata/mh1/live_txs')
PUMP = '6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P'
BOTS = {'FMN': 'FMN9nz2fs1X9XEVLi58VtQoJfsX75pySEsmvDQaTu25X', '8qt': '8qtTJ6UPTw2gWwxrJtCjxFU8drkPRDeENZ6e9Af9QxXT'}
AGENT = ('Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA', 'BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s')
def rpc(m, p):
    for i in range(5):
        time.sleep(1.05)
        try:
            r = json.load(urllib.request.urlopen(urllib.request.Request(U, json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode(), {"Content-Type": "application/json"}), timeout=40))
            if 'error' in r: print('  rpc error', str(r['error'])[:120]); continue
            return r.get('result')
        except Exception as e:
            print('  retry', type(e).__name__); time.sleep(3)
def get(sig):
    f = os.path.join(OUT, sig + '.json')
    if os.path.exists(f): return json.load(open(f))
    t = rpc('getTransaction', [sig, {"encoding": "json", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}])
    if t: json.dump(t, open(f, 'w'))
    return t
def keys(t): return t['transaction']['message']['accountKeys'] + (t['meta'].get('loadedAddresses') or {}).get('writable', []) + (t['meta'].get('loadedAddresses') or {}).get('readonly', [])
def main():
    ap = argparse.ArgumentParser(); ap.add_argument('--per-bot', type=int, default=8); ap.add_argument('--users', type=int, default=8)
    a = ap.parse_args(); os.makedirs(OUT, exist_ok=True)
    curves = []
    for name, w in BOTS.items():
        sg = rpc('getSignaturesForAddress', [w, {"limit": 60}]) or []
        ok = [s['signature'] for s in sg if s.get('err') is None]
        bad = [s['signature'] for s in sg if s.get('err') is not None]
        print(name, 'signatures', len(sg), 'ok', len(ok), 'failed', len(bad))
        for s in ok[:a.per_bot] + bad[:2]:
            t = get(s)
            if not t: continue
            k = keys(t)
            for ix in t['transaction']['message']['instructions']:
                if k[ix['programIdIndex']] == PUMP and len(ix['accounts']) > 6: curves.append((k[ix['accounts'][5]], k[ix['accounts'][1]]))
    seen = set(); n = 0
    for curve, mint in curves:
        if curve in seen or n >= a.users: continue
        seen.add(curve)
        sg = rpc('getSignaturesForAddress', [curve, {"limit": 40}]) or []
        for s in sg:
            if s.get('err') is not None or n >= a.users: continue
            t = get(s['signature'])
            if not t: continue
            signer = t['transaction']['message']['accountKeys'][0]
            if signer in AGENT or signer in BOTS.values(): continue
            n += 1
            if n % 3 == 0: break
    print('files', len(os.listdir(OUT)))
if __name__ == '__main__': main()
