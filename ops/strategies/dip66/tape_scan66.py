#!/usr/bin/env python3
"""dip66 (from dip64's scratch/sim/tape_scan.py; RUN from argv[3], the newest chunk skipped) simulations, the OFFLINE candidate search: live Mayhem tokens, holders, empty accounts, completed curves from the LOCAL
collector tape (no RPC). usage: python3 -I tape_scan.py N_CHUNKS OUT.json"""
import sys, os, json, gzip, base64, struct, subprocess, time
RUN = sys.argv[3] if len(sys.argv) > 3 else '/data/tapes/collect/run_20261206_2315/txs'
AGENT_SIGNER = 'Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA'; AGENT_USER = 'BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s'
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58e(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = B58[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s
FLOOR = 279_900_000_000_000
def trade(ev):
    try: d = base64.b64decode(ev)
    except Exception: return None
    if len(d) < 129 or d[:8] != bytes.fromhex('bddb7fd34ee661ee'): return None
    sol, tok = struct.unpack_from('<QQ', d, 40)
    vsol, vtok, rsol, rtok = struct.unpack_from('<QQQQ', d, 97)
    return {'mint': b58e(d[8:40]), 'sol': sol, 'tok': tok, 'buy': d[56] == 1, 'user': b58e(d[57:89]), 'vsol': vsol, 'vtok': vtok, 'rsol': rsol, 'rtok': rtok}
def main():
    n = int(sys.argv[1]); out = sys.argv[2]
    files = sorted(f for f in os.listdir(RUN) if f.startswith('txs_') and f.endswith('.jsonl.gz'))[:-1][-n:]  # dip66: the newest chunk (still being written) is skipped
    # pass 1: the agent's txs -> the Mayhem mints
    may = {}
    for f in files:
        p = subprocess.Popen('gzip -dc -- %s 2>/dev/null | grep -F %s' % (os.path.join(RUN, f), AGENT_SIGNER), shell=True, stdout=subprocess.PIPE)
        for l in p.stdout:
            try: x = json.loads(l)
            except Exception: continue
            if x.get('err') is not None: continue
            for e in x.get('ev') or []:
                if not e.startswith('vdt/007mYe'): continue
                t = trade(e)
                if t: may.setdefault(t['mint'], 0); may[t['mint']] += 1
    print('agent-traded mints in %d chunks: %d' % (len(files), len(may)), file=sys.stderr)
    # pass 2: every trade on those mints (grep on the 'pump' suffix would not narrow; filter in python on "mints")
    toks = {m: {'n_agent': c, 'last': None, 'slot': 0, 'w': {}, 'trades': 0} for m, c in may.items()}
    last_slot = 0
    for f in files:
        p = subprocess.Popen('gzip -dc -- %s 2>/dev/null | grep -F vdt/007mYe' % os.path.join(RUN, f), shell=True, stdout=subprocess.PIPE)
        for l in p.stdout:
            i = l.find(b'"mints":["')
            if i < 0: continue
            j = l.find(b']', i)
            ms = l[i + 9:j].decode().replace('"', '').split(',')
            if not any(m in toks for m in ms): continue
            try: x = json.loads(l)
            except Exception: continue
            if x.get('err') is not None: continue
            last_slot = max(last_slot, x['s'])
            for e in x.get('ev') or []:
                if not e.startswith('vdt/007mYe'): continue
                t = trade(e)
                if not t or t['mint'] not in toks: continue
                k = toks[t['mint']]
                k['trades'] += 1
                if (x['s'], x['i']) >= (k['slot'], k.get('idx', -1)):
                    k['last'] = {q: t[q] for q in ('vsol', 'vtok', 'rsol', 'rtok')}; k['slot'] = x['s']; k['idx'] = x['i']
                w = k['w'].setdefault(t['user'], {'net': 0, 'buys': 0, 'sells': 0, 'slot': 0, 'payer': (x.get('signers') or [None])[0]})
                w['net'] += t['tok'] if t['buy'] else -t['tok']
                w['buys' if t['buy'] else 'sells'] += 1
                w['slot'] = x['s']
    res = {'files': files, 'last_slot': last_slot, 'tokens': toks, 't': time.time()}
    json.dump(res, open(out, 'w'))
    act = [(m, k) for m, k in toks.items() if k['last']]
    print('tokens with trades: %d, last slot %d' % (len(act), last_slot), file=sys.stderr)
    for lo, hi in ((0, 0.25), (0.25, 0.7), (0.7, 1.6), (1.6, 2.4), (2.4, 10), (10, 1e9)):
        b = [(m, k) for m, k in act if lo <= k['last']['vsol'] / 1e9 < hi]
        live = [(m, k) for m, k in b if k['last']['rtok'] > 0 and last_slot - k['slot'] < 1500]
        print('  vsol %.2f..%.2f: %d tokens, %d live (traded in the last 1500 slots, not complete)' % (lo, hi, len(b), len(live)), file=sys.stderr)
    comp = [(m, k) for m, k in act if k['last']['rtok'] == 0 or k['last']['vtok'] <= FLOOR]
    print('  completed curves: %d' % len(comp), file=sys.stderr)
if __name__ == '__main__': main()
