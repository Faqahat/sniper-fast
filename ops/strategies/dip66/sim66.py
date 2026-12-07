#!/usr/bin/env python3
"""dip66 MH3-O: READ-ONLY simulations of the arm's transactions on mainnet (the RPC half; the bytes come from the engine's own builders:
target/release/mh2_sim = mh2arm::copy_ixs / sell_exact_ixs / close_ixs, the functions MH3's fire and sell call; the engine test
dip66_mh3_fire_bytes_and_landing pins that MH3's fire IS copy_ixs with these numbers).
Public RPC https://api.mainnet-beta.solana.com only (no key); at most 10 calls per 10 s (one call per 1.1 s, all methods); every
answer cached in --cache (a re-run asks nothing it asked before). Calls: getSlot, getMultipleAccounts, getTokenAccountsByOwner (the
FRA wallet's own token accounts, once), simulateTransaction (sigVerify false, replaceRecentBlockhash true). Nothing is signed or sent.

  A  the MH3 buy: 0.02 SOL, min out at 1.02 x the price now (the post-dump price stands for "now": nobody bought since), one copy,
     CU limit 100,000, CU price 1,000, no tip, the run's --loaded-data-limit 16 MiB last, fee payer = the FRA wallet
     2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE (sigVerify false: no key needed): fills? CU used, loaded bytes
  B  the limit when someone bought first: min out at 1.02 x p_after with the price now 5% above p_after (pump's 6042 expected), and
     1% above (fills: under the 2% limit)
  C  the sell (MH3 uses MH2-R's sell: sell_exact_ixs, CU limit 120,000, CU price 375,000 = a 50,000-lamport fee) with the close
     inside, and keeping the account; payer = a third-party HOLDER of the token (the FRA wallet holds none of these tokens); the FRA
     wallet's own token accounts are listed (a leftover Mayhem bag of stage 1 would be sold in simulation too)

usage: python3 -I sim66.py --cands cands.json --out sim66_results.json --cache sim66_cache.json [--bin PATH] [--n 6]"""
import json, time, urllib.request, urllib.error, sys, os, struct, base64, subprocess, argparse, math, hashlib

U = "https://api.mainnet-beta.solana.com"
FRA = '2g7rYv7yCQuNsxUfr5B61LBfkhYzHMhYTZkcZ6e2iTLE'
AGENT_USER = 'BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s'
SYS = '11111111111111111111111111111111'; T22 = 'TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb'; PUMP = '6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P'
GAP = 1.1
_last = [0.0]
CALLS = {}
CACHE = {}
CACHE_PATH = None

def rpc(m, p, tries=5, cache=True):
    key = hashlib.sha256((m + json.dumps(p, sort_keys=True)).encode()).hexdigest()
    if cache and key in CACHE: return CACHE[key]
    for i in range(tries):
        dt = time.time() - _last[0]
        if dt < GAP: time.sleep(GAP - dt)
        _last[0] = time.time()
        CALLS[m] = CALLS.get(m, 0) + 1
        try:
            req = urllib.request.Request(U, json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode(), {"Content-Type": "application/json"})
            r = json.load(urllib.request.urlopen(req, timeout=40))
            if 'error' in r:
                print('  rpc error', m, str(r['error'])[:200], file=sys.stderr); time.sleep(4 + 4 * i); continue
            out = r.get('result')
            if cache:
                CACHE[key] = out
                json.dump(CACHE, open(CACHE_PATH, 'w'))
            return out
        except urllib.error.HTTPError as e:
            print('  http', e.code, m, file=sys.stderr); time.sleep(12 * (i + 1))
        except Exception as e:
            print('  retry', m, type(e).__name__, str(e)[:80], file=sys.stderr); time.sleep(4 + 4 * i)
    return None

BIN = None
def tool(*a):
    r = subprocess.run([BIN, *map(str, a)], capture_output=True, text=True)
    if r.returncode != 0: raise SystemExit('mh2_sim failed: %s %s' % (a, r.stderr))
    return r.stdout.strip(), r.stderr.strip()

_info = {}
def info(payer, mint):
    k = (payer, mint)
    if k not in _info: _info[k] = json.loads(tool('--info', '--payer', payer, '--mint', mint)[0])
    return _info[k]

def accounts(addrs):
    out = {}
    addrs = list(dict.fromkeys(addrs))
    for i in range(0, len(addrs), 100):
        b = addrs[i:i + 100]
        v = (rpc('getMultipleAccounts', [b, {"encoding": "base64", "commitment": "processed"}], cache=False) or {}).get('value')
        if v is None: raise SystemExit('getMultipleAccounts failed')
        out.update(dict(zip(b, v)))
    return out

def curve_of(v):
    if not v or v.get('owner') != PUMP: return None
    d = base64.b64decode(v['data'][0])
    if len(d) < 49: return None
    vt, vs, rt, rs, sup = struct.unpack_from('<QQQQQ', d, 8)
    quote = base64.b64encode(d[83:115]).decode() if len(d) >= 115 else None
    return {'vtok': vt, 'vsol': vs, 'rtok': rt, 'rsol': rs, 'complete': d[48], 'len': len(d), 'quote_zero': len(d) < 115 or d[83:115] == bytes(32)}

def tok_of(v):
    if not v or v.get('owner') != T22: return None
    d = base64.b64decode(v['data'][0])
    if len(d) < 72: return None
    return {'amount': struct.unpack_from('<Q', d, 64)[0], 'len': len(d)}

def sim(b64, post=None):
    cfg = {"sigVerify": False, "replaceRecentBlockhash": True, "encoding": "base64", "commitment": "processed"}
    if post: cfg["accounts"] = {"encoding": "base64", "addresses": post}
    r = rpc('simulateTransaction', [b64, cfg], cache=True)
    v = (r or {}).get('value') or {}
    return {'err': v.get('err'), 'cu': v.get('unitsConsumed'), 'logs': v.get('logs') or [], 'post': v.get('accounts'), 'slot': (r or {}).get('context', {}).get('slot'), 'none': r is None,
            'loaded': v.get('loadedAccountsDataSize')}

def err_text(e):
    if e is None: return ''
    ie = e.get('InstructionError') if isinstance(e, dict) else None
    if not ie: return 'tx:' + json.dumps(e)
    n, k = ie
    if isinstance(k, dict) and 'Custom' in k: return 'ix%d:custom:0x%x' % (n, k['Custom'])
    return 'ix%d:ie:%s' % (n, k if isinstance(k, str) else json.dumps(k))

def per_ix(logs):
    out = []
    for l in logs:
        if ' consumed ' in l and ' of ' in l and l.startswith('Program '):
            p = l.split()
            try: out.append((p[1][:6], int(p[3])))
            except Exception: pass
    return out

def main():
    global BIN, CACHE_PATH, CACHE
    ap = argparse.ArgumentParser()
    ap.add_argument('--cands', required=True); ap.add_argument('--out', required=True); ap.add_argument('--cache', required=True)
    ap.add_argument('--bin', default='/home/it/sniper-dip66/target/release/mh2_sim'); ap.add_argument('--n', type=int, default=6)
    a = ap.parse_args()
    BIN = a.bin; CACHE_PATH = a.cache
    if os.path.exists(a.cache): CACHE = json.load(open(a.cache))
    C = json.load(open(a.cands))
    toks, last = C['tokens'], C['last_slot']
    res = {'t0': time.time(), 'tape_last_slot': last, 'cases': [], 'tokens': {}, 'fra': {}}
    def add(item, case, mint, payer, r, **kw):
        e = dict(item=item, case=case, mint=mint, payer=payer, err=r['err'], err_text=err_text(r['err']), classified=tool('--classify', err_text(r['err']))[0] if r['err'] else 'ok',
                 cu=r['cu'], loaded=r.get('loaded'), sim_slot=r['slot'], per_ix=per_ix(r['logs']), **kw)
        if r['err'] is not None: e['logs'] = r['logs'][-12:]
        if r.get('post') is not None: e['post'] = [None if x is None else {'owner': x['owner'], 'lamports': x['lamports'], 'tok': tok_of(x)} for x in r['post']]
        res['cases'].append(e)
        print('  [%s] %-26s %s payer %s -> %s CU %s loaded %s %s' % (item, case, mint[:8], payer[:8], 'ok' if r['err'] is None else json.dumps(r['err']), r['cu'], r.get('loaded'),
              ' '.join('%s=%s' % (k, v) for k, v in kw.items() if k in ('vsol', 'lift', 'amount', 'keep'))), file=sys.stderr)
        json.dump(res, open(a.out, 'w'), indent=1)
        return e
    # ---- candidates: live Mayhem tokens of the pool band [0.25, 2.4) SOL (the tape), holders -------------------------------------
    live = sorted([(m, k) for m, k in toks.items() if k['last'] and k['last']['rtok'] > 0 and last - k['slot'] < 3000 and 0.25e9 <= k['last']['vsol'] < 2.4e9], key=lambda x: -x[1]['slot'])
    chosen = [m for m, _ in live[:a.n * 3]]
    def holders(m, n=6):
        ws = [(w, x) for w, x in toks[m]['w'].items() if x['net'] > 0 and x.get('payer') == w and w not in (AGENT_USER,)]
        return [w for w, _ in sorted(ws, key=lambda z: -z[1]['slot'])[:n]]
    need = [FRA]
    i0 = info(FRA, chosen[0])
    need += [i0['wsol_ata'], i0['user_volume']]
    for m in chosen:
        need += [info(FRA, m)['curve'], info(FRA, m)['ata']]
        for w in holders(m): need += [w, info(w, m)['ata']]
    A = accounts(need)
    fra = A.get(FRA) or {}
    res['fra'] = {'lamports': fra.get('lamports'), 'wsol_account': A.get(i0['wsol_ata']) is not None, 'volume_account': A.get(i0['user_volume']) is not None}
    print('FRA wallet %s: %.6f SOL, WSOL account %s, pump volume account %s' % (FRA, (fra.get('lamports') or 0) / 1e9, res['fra']['wsol_account'], res['fra']['volume_account']), file=sys.stderr)
    # the FRA wallet's own Token-2022 accounts (a leftover bag would show here)
    own = rpc('getTokenAccountsByOwner', [FRA, {"programId": T22}, {"encoding": "jsonParsed", "commitment": "processed"}], cache=False) or {}
    bags = []
    for x in own.get('value') or []:
        try:
            t = x['account']['data']['parsed']['info']; amt = int(t['tokenAmount']['amount'])
            bags.append({'account': x['pubkey'], 'mint': t['mint'], 'amount': amt})
        except Exception: pass
    res['fra']['token2022_accounts'] = bags
    print('FRA wallet Token-2022 accounts: %d (%d with tokens)' % (len(bags), sum(1 for b in bags if b['amount'] > 0)), file=sys.stderr)
    slot = rpc('getSlot', [{"commitment": "processed"}], cache=False)
    res['slot'] = slot
    cur = {}
    for m in chosen:
        c = curve_of(A.get(info(FRA, m)['curve']))
        if c and not c['complete'] and c['rtok'] > 0 and c['quote_zero'] and 0.25e9 <= c['vsol'] < 2.4e9 and A.get(info(FRA, m)['ata']) is None: cur[m] = c
    use = list(cur)[:a.n]
    for m in use: res['tokens'][m] = cur[m]
    print('slot %s; tokens in the band now (SOL-quoted, not complete, FRA holds none): %d of %d' % (slot, len(use), len(chosen)), file=sys.stderr)
    SPEND = 20_000_000
    def min_out(v, k, drop):
        return json.loads(tool('--quote', '--vsol', int(v), '--vtok', int(k), '--spend', SPEND, '--drop', drop)[0])['min_out']
    def copy(m, mo, ll=True):
        args = ['--case', 'copy', '--payer', FRA, '--mint', m, '--spend', SPEND, '--min-out', mo, '--deadline', slot + 400, '--cu-limit', 100_000, '--cu-price', 1_000]
        if ll: args += ['--ll', 16_777_216]
        return tool(*args)[0]
    # ---- A. the MH3 buy at 1.02 x the price now --------------------------------------------------------------------------------
    for m in use:
        c = cur[m]
        mo = min_out(c['vsol'], c['vtok'], -0.02)
        add('A', 'mh3_buy', m, FRA, sim(copy(m, mo), post=[info(FRA, m)['ata']]), vsol=c['vsol'], min_out=mo, spend=SPEND, cu_limit=100_000, cu_price=1_000, ll=16_777_216)
    # ---- B. someone bought first: the price now is 5% (refused) / 1% (fills) above p_after ----------------------------------------
    for m in use[:3]:
        c = cur[m]
        for lift in (1.05, 1.01):
            # p_after on the same curve (V K constant): V' = V / sqrt(lift), K' = K sqrt(lift)
            v, k = c['vsol'] / math.sqrt(lift), c['vtok'] * math.sqrt(lift)
            mo = min_out(v, k, -0.02)
            add('B', 'mh3_buy_after_a_buyer', m, FRA, sim(copy(m, mo)), vsol=c['vsol'], lift=lift, min_out=mo, spend=SPEND)
    # ---- C. the sell (with the close inside / keeping the account) by a holder ----------------------------------------------------
    n = 0
    for m in use + [x for x in chosen if x not in use]:
        if n >= 3: break
        for w in holders(m):
            t = tok_of(A.get(info(w, m)['ata'])); v = A.get(w)
            c = curve_of(A.get(info(FRA, m)['curve']))
            if not (t and t['amount'] > 0 and v and v['owner'] == SYS and v['lamports'] > 1_000_000 and c and not c['complete'] and c['quote_zero']): continue
            # the sale must fit the pool's real SOL (mh2::sellable): sell a part when the holder's tokens are worth more
            amt = t['amount']
            if amt * c['vsol'] / (c['vtok'] + amt) > c['rsol']: amt = int(c['rsol'] * c['vtok'] / (c['vsol'] - c['rsol']) * 0.97)
            for keep in (False, True):
                args = ['--case', 'sell', '--payer', w, '--mint', m, '--amount', amt, '--cu-limit', 120_000, '--cu-price', 375_000] + (['--keep'] if keep else [])
                add('C', 'sell_keep_account' if keep else 'sell_close_inside', m, w, sim(tool(*args)[0], post=[info(w, m)['ata']]), amount=amt, held=t['amount'], keep=keep, cu_limit=120_000, cu_price=375_000)
            n += 1
            break
    # a leftover bag in the FRA wallet itself: its sell with the close inside, payer = the FRA wallet
    for b in [b for b in bags if b['amount'] > 0][:2]:
        args = ['--case', 'sell', '--payer', FRA, '--mint', b['mint'], '--amount', b['amount'], '--cu-limit', 120_000, '--cu-price', 375_000]
        add('C', 'fra_bag_sell_close_inside', b['mint'], FRA, sim(tool(*args)[0]), amount=b['amount'], keep=False)
    res['calls'] = CALLS
    res['t1'] = time.time()
    json.dump(res, open(a.out, 'w'), indent=1)
    print('RPC calls: %s' % CALLS, file=sys.stderr)

if __name__ == '__main__': main()
