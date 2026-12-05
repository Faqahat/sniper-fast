#!/usr/bin/env python3
"""dip64 MH2-R: READ-ONLY simulations of the arm's transactions on mainnet (the RPC half; the transactions are built by the engine's
builders: target/release/mh2_sim). Public RPC https://api.mainnet-beta.solana.com (no key), at most one call per 2.6 s per method.
Calls: getSlot, getMultipleAccounts, getTokenLargestAccounts, simulateTransaction (sigVerify false, replaceRecentBlockhash true).
Nothing is signed, nothing is sent. Fee payers are PUBLIC addresses of third-party wallets found on the local collector tape
(tape_scan.py: no RPC): a funded wallet without the token for a buy copy, a holder for "account exists" and the sells.

  START_FRA_MH2.md section 4:
  1  a buy copy on live Mayhem tokens of the three pool bands: success and CU used
  2  the same copy with a payer that already has the token account: fails at the account create
  3  a lane-probe try: fails at the slot guard, per lane kind
  4  the sell with the close inside / keeping the account, and the separate CloseAccount
  5  a sell on a completed curve: pump's 6005
  6  dip64d: a buy copy / a lane-probe try WITH the run's --loaded-data-limit (SetLoadedAccountsDataSizeLimit last): it loads and
     fills at 16 MiB; the simulation's loadedAccountsDataSize; the refusal at a limit that is too small

usage: python3 -I sim64.py --cands tape_cands.json --out sim_results.json [--only 1,2,3,4,5]"""
import json, time, urllib.request, urllib.error, sys, os, struct, base64, subprocess, argparse, statistics

U = "https://api.mainnet-beta.solana.com"
BIN = "/home/it/sniper-dip64/target/release/mh2_sim"
AGENT_USER = 'BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s'; AGENT_SIGNER = 'Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA'
SYS = '11111111111111111111111111111111'; T22 = 'TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb'; PUMP = '6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P'
GAP = 2.6
_last = {}
CALLS = {}

def rpc(m, p, tries=5):
    for i in range(tries):
        dt = time.time() - _last.get(m, 0.0)
        if dt < GAP: time.sleep(GAP - dt)
        _last[m] = time.time()
        CALLS[m] = CALLS.get(m, 0) + 1
        try:
            req = urllib.request.Request(U, json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode(), {"Content-Type": "application/json"})
            r = json.load(urllib.request.urlopen(req, timeout=40))
            if 'error' in r:
                print('  rpc error', m, str(r['error'])[:200], file=sys.stderr); time.sleep(4 + 4 * i); continue
            return r.get('result')
        except urllib.error.HTTPError as e:
            print('  http', e.code, m, file=sys.stderr); time.sleep(12 * (i + 1))
        except Exception as e:
            print('  retry', m, type(e).__name__, str(e)[:80], file=sys.stderr); time.sleep(4 + 4 * i)
    return None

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
    """getMultipleAccounts in batches of 100 -> {address: value or None}"""
    out = {}
    addrs = list(dict.fromkeys(addrs))
    for i in range(0, len(addrs), 100):
        b = addrs[i:i + 100]
        v = (rpc('getMultipleAccounts', [b, {"encoding": "base64", "commitment": "processed"}]) or {}).get('value')
        if v is None: raise SystemExit('getMultipleAccounts failed')
        out.update(dict(zip(b, v)))
    return out

def curve_of(v):
    if not v or v.get('owner') != PUMP: return None
    d = base64.b64decode(v['data'][0])
    if len(d) < 49: return None
    vt, vs, rt, rs, sup = struct.unpack_from('<QQQQQ', d, 8)
    return {'vtok': vt, 'vsol': vs, 'rtok': rt, 'rsol': rs, 'complete': d[48], 'len': len(d)}

def tok_of(v):
    if not v or v.get('owner') != T22: return None
    d = base64.b64decode(v['data'][0])
    if len(d) < 72: return None
    return {'amount': struct.unpack_from('<Q', d, 64)[0], 'len': len(d)}

def sim(b64, post=None):
    cfg = {"sigVerify": False, "replaceRecentBlockhash": True, "encoding": "base64", "commitment": "processed"}
    if post: cfg["accounts"] = {"encoding": "base64", "addresses": post}
    r = rpc('simulateTransaction', [b64, cfg])
    v = (r or {}).get('value') or {}
    return {'err': v.get('err'), 'cu': v.get('unitsConsumed'), 'logs': v.get('logs') or [], 'post': v.get('accounts'), 'slot': (r or {}).get('context', {}).get('slot'), 'none': r is None,
            'loaded': v.get('loadedAccountsDataSize')}

def per_ix(logs):
    """the top-level programs' 'consumed N of M' lines, in order"""
    out = []
    for l in logs:
        if ' consumed ' in l and ' of ' in l and l.startswith('Program '):
            p = l.split()
            try: out.append((p[1][:6], int(p[3])))
            except Exception: pass
    return out

def band_of(vsol):
    v = vsol / 1e9
    return 1 if 0.25 <= v < 0.7 else 2 if 0.7 <= v < 1.6 else 3 if 1.6 <= v < 2.4 else 0
SIZE = {1: 20_000_000, 2: 57_000_000, 3: 100_000_000}
# the example profile of START_FRA_MH2.md section 3: copy i goes at CU price 350,000 + i
RECIPE = [('helius', 100_000), ('iris', 100_000), (None, 0)]

def err_text(e):
    """the executed feed's error text of a failed tx (rec::tx_error's form) from the RPC's err JSON"""
    if e is None: return ''
    ie = e.get('InstructionError') if isinstance(e, dict) else None
    if not ie: return 'tx:' + json.dumps(e)
    n, k = ie
    if isinstance(k, dict) and 'Custom' in k: return 'ix%d:custom:0x%x' % (n, k['Custom'])
    return 'ix%d:ie:%s' % (n, k if isinstance(k, str) else json.dumps(k))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--cands', required=True); ap.add_argument('--out', required=True); ap.add_argument('--only', default='1,2,3,4,5')
    ap.add_argument('--per-band', type=int, default=3)
    a = ap.parse_args()
    only = set(a.only.split(','))
    C = json.load(open(a.cands))
    toks, last = C['tokens'], C['last_slot']
    res = {'t0': time.time(), 'tape_last_slot': last, 'cases': [], 'tokens': {}, 'payers': {}}
    # ---- candidates from the tape -------------------------------------------------------------------------------------------------
    live = sorted([(m, k) for m, k in toks.items() if k['last'] and k['last']['rtok'] > 0 and last - k['slot'] < 4000 and band_of(k['last']['vsol'])], key=lambda x: -x[1]['slot'])
    by_band = {1: [], 2: [], 3: []}
    for m, k in live:
        b = band_of(k['last']['vsol'])
        if len(by_band[b]) < a.per_band + 2: by_band[b].append(m)
    complete = [m for m, k in toks.items() if k['last'] and (k['last']['rtok'] == 0)]
    # wallets that sign their own trades (user == fee payer), busiest first: payer candidates
    act = {}
    for m, k in toks.items():
        for w, x in k['w'].items():
            if x.get('payer') == w and w not in (AGENT_USER, AGENT_SIGNER): act[w] = act.get(w, 0) + x['buys'] + x['sells']
    payers = [w for w, _ in sorted(act.items(), key=lambda x: -x[1])[:24]]
    chosen = [m for b in (1, 2, 3) for m in by_band[b]]
    def holders(m, n=4):
        ws = [(w, x) for w, x in toks[m]['w'].items() if x['net'] > 0 and x.get('payer') == w and w not in (AGENT_USER,)]
        return [w for w, _ in sorted(ws, key=lambda z: -z[1]['slot'])[:n]]
    def emptied(m, n=3):
        ws = [(w, x) for w, x in toks[m]['w'].items() if x['net'] <= 0 and x['sells'] > 0 and x['buys'] > 0 and x.get('payer') == w and w not in (AGENT_USER,)]
        return [w for w, _ in sorted(ws, key=lambda z: -z[1]['slot'])[:n]]
    print('tape: last slot %d; live band tokens %s; completed curves %d; payer candidates %d' % (last, {b: len(v) for b, v in by_band.items()}, len(complete), len(payers)), file=sys.stderr)
    # ---- batch 1: the curves now, the payer candidates ---------------------------------------------------------------------------
    need = []
    for m in chosen + complete: need.append(info(payers[0], m)['curve'])
    for w in payers:
        i = info(w, chosen[0])
        need += [w, i['wsol_ata'], i['user_volume']]
    A = accounts(need)
    cur = {m: curve_of(A.get(info(payers[0], m)['curve'])) for m in chosen + complete}
    P = {}
    for w in payers:
        i = info(w, chosen[0]); v = A.get(w)
        if not v or v['owner'] != SYS: continue
        P[w] = {'lamports': v['lamports'], 'wsol': A.get(i['wsol_ata']) is not None, 'vol': A.get(i['user_volume']) is not None}
    rich = [w for w in P if P[w]['lamports'] > 400_000_000]
    with_wsol = [w for w in rich if P[w]['wsol'] and P[w]['vol']]
    no_wsol = [w for w in rich if not P[w]['wsol']]
    print('payers: %d funded (> 0.4 SOL), %d with a WSOL account and a volume account, %d without a WSOL account' % (len(rich), len(with_wsol), len(no_wsol)), file=sys.stderr)
    res['payers'] = {w: P[w] for w in rich}
    # the tokens to use: per band (by the curve NOW), not complete
    use = {1: [], 2: [], 3: []}
    for m in chosen:
        c = cur.get(m)
        if not c or c['complete'] or c['rtok'] == 0: continue
        b = band_of(c['vsol'])
        if b and len(use[b]) < a.per_band: use[b].append(m)
    comp_now = [m for m in complete + chosen if cur.get(m) and cur[m]['complete']]
    for m in chosen + complete:
        if cur.get(m): res['tokens'][m] = dict(cur[m], band=band_of(cur[m]['vsol']))
    print('tokens now: band 1 %d, band 2 %d, band 3 %d; complete %d' % (len(use[1]), len(use[2]), len(use[3]), len(comp_now)), file=sys.stderr)
    all_use = [m for b in (1, 2, 3) for m in use[b]]
    # ---- batch 2: per token: the chosen payers' token accounts (must be absent), holders, emptied accounts -----------------------------
    need = []
    for m in all_use:
        for w in (with_wsol[:6] + no_wsol[:2]): need.append(info(w, m)['ata'])
        for w in holders(m) + emptied(m): need += [w, info(w, m)['ata']]
    for m in comp_now:
        for w in holders(m, 6): need += [w, info(w, m)['ata']]
    B = accounts(need)
    slot = rpc('getSlot', [{"commitment": "processed"}])
    res['slot'] = slot
    print('slot %s' % slot, file=sys.stderr)
    def add(item, case, mint, payer, r, **kw):
        e = dict(item=item, case=case, mint=mint, payer=payer, err=r['err'], err_text=err_text(r['err']), cu=r['cu'], loaded=r.get('loaded'), sim_slot=r['slot'], per_ix=per_ix(r['logs']), **kw)
        if r['err'] is not None or kw.get('keep_logs'): e['logs'] = r['logs'][-14:]
        if r.get('post') is not None: e['post'] = [None if x is None else {'owner': x['owner'], 'lamports': x['lamports'], 'tok': tok_of(x)} for x in r['post']]
        res['cases'].append(e)
        print('  [%s] %-22s %s payer %s -> %s CU %s %s' % (item, case, mint[:8], payer[:8], 'ok' if r['err'] is None else json.dumps(r['err']), r['cu'], ' '.join('%s=%s' % (k, v) for k, v in dict(kw, loaded=r.get('loaded')).items() if k in ('band', 'cu_limit', 'lane', 'amount', 'classified', 'll', 'wallet', 'loaded'))), file=sys.stderr)
        json.dump(res, open(a.out, 'w'), indent=1)
        return e
    def tip_args(kind, tip): return [] if kind is None else ['--tip-kind', kind, '--tip', tip]
    def min_out(c, spend, drop):
        return json.loads(tool('--quote', '--vsol', c['vsol'], '--vtok', c['vtok'], '--spend', spend, '--drop', drop)[0])['min_out']
    def copy(mint, payer, c, cu_limit, i=0, drop=-0.09, spend=None):
        spend = spend or SIZE[band_of(c['vsol'])]
        kind, tip = RECIPE[i]
        b64, _ = tool('--case', 'copy', '--payer', payer, '--mint', mint, '--spend', spend, '--min-out', min_out(c, spend, drop), '--deadline', slot + 400, '--cu-limit', cu_limit, '--cu-price', 350_000 + i, *tip_args(kind, tip))
        return b64, spend
    # ---- 1. the buy copy -----------------------------------------------------------------------------------------------------------
    if '1' in only:
        for bnd in (1, 2, 3):
            for j, m in enumerate(use[bnd]):
                c = cur[m]
                free = [w for w in with_wsol if B.get(info(w, m)['ata']) is None]
                for w in list(dict.fromkeys(free[(j + q) % len(free)] for q in range(2))) if free else []:
                    b64, spend = copy(m, w, c, 100_000)
                    r = sim(b64, post=[info(w, m)['ata']])
                    e = add('1', 'copy', m, w, r, band=bnd, spend=spend, cu_limit=100_000, vsol=c['vsol'], lane='helius tip 100000', classified=tool('--classify', err_text(r['err']), '--tip')[0])
                    # ran out of compute at 100,000: measure at 200,000
                    if r['err'] is not None and 'omput' in json.dumps(r['err']) + ' '.join(r['logs'][-3:]):
                        b64, _ = copy(m, w, c, 200_000)
                        add('1', 'copy_measure', m, w, sim(b64), band=bnd, spend=spend, cu_limit=200_000)
                    # the same copy at the spec's 90,000 where it is close
                    elif r['err'] is None and r['cu'] and r['cu'] > 84_000:
                        b64, _ = copy(m, w, c, 90_000)
                        add('1', 'copy_at_90k', m, w, sim(b64), band=bnd, spend=spend, cu_limit=90_000)
        # the three copies of one fire (lane tips of the example recipe; CU price + the copy's index)
        m = (use[2] or use[1] or use[3] or [None])[0]
        if m:
            w = [w for w in with_wsol if B.get(info(w, m)['ata']) is None][-1]
            for i in (1, 2):
                b64, spend = copy(m, w, cur[m], 100_000, i=i)
                add('1', 'copy_%d' % i, m, w, sim(b64), band=band_of(cur[m]['vsol']), spend=spend, cu_limit=100_000, lane='%s tip %s' % RECIPE[i])
            # the price did NOT fall (min tokens out at 0.60 x the price now): pump's 6042 at the buy
            b64, spend = copy(m, w, cur[m], 100_000, drop=0.40)
            r = sim(b64)
            add('1', 'copy_no_drop_6042', m, w, r, band=band_of(cur[m]['vsol']), spend=spend, cu_limit=100_000, classified=tool('--classify', err_text(r['err']), '--tip')[0])
        # a wallet WITHOUT a WSOL account (a new wallet's first buy creates it)
        for m in [x for x in (use[1][:1] + use[2][:1] + use[3][:1])]:
            fr = [w for w in no_wsol if B.get(info(w, m)['ata']) is None]
            if not fr: continue
            b64, spend = copy(m, fr[0], cur[m], 200_000)
            add('1', 'copy_no_wsol_account', m, fr[0], sim(b64), band=band_of(cur[m]['vsol']), spend=spend, cu_limit=200_000)
    # ---- 2. a copy by a wallet that already has the token account ----------------------------------------------------------------
    hold = {}
    for m in all_use + comp_now:
        for w in holders(m, 6):
            t = tok_of(B.get(info(w, m)['ata'])); v = B.get(w)
            if t and t['amount'] > 0 and v and v['owner'] == SYS and v['lamports'] > 2_000_000: hold.setdefault(m, []).append((w, t['amount'], v['lamports']))
    empt = {}
    for m in all_use:
        for w in emptied(m):
            t = tok_of(B.get(info(w, m)['ata'])); v = B.get(w)
            if t and t['amount'] == 0 and v and v['owner'] == SYS and v['lamports'] > 2_000_000: empt.setdefault(m, []).append((w, v['lamports']))
    print('holders with a token account: %s; empty token accounts: %s' % ({m[:6]: len(v) for m, v in hold.items()}, {m[:6]: len(v) for m, v in empt.items()}), file=sys.stderr)
    if '2' in only:
        n = 0
        for m in all_use:
            if m not in hold or n >= 3: continue
            w = hold[m][0][0]
            b64, spend = copy(m, w, cur[m], 100_000)
            r = sim(b64)
            add('2', 'copy_account_exists', m, w, r, band=band_of(cur[m]['vsol']), spend=spend, cu_limit=100_000, held=hold[m][0][1], classified=tool('--classify', err_text(r['err']), '--tip')[0], keep_logs=True)
            n += 1
        # ... and with an EMPTY token account left open (a sold position whose account was kept)
        for m in all_use:
            if m not in empt: continue
            w = empt[m][0][0]
            b64, spend = copy(m, w, cur[m], 100_000)
            r = sim(b64)
            add('2', 'copy_empty_account_exists', m, w, r, band=band_of(cur[m]['vsol']), spend=spend, cu_limit=100_000, classified=tool('--classify', err_text(r['err']), '--tip')[0], keep_logs=True)
            break
    # ---- 3. the lane probe's try, per lane kind --------------------------------------------------------------------------------
    if '3' in only and all_use:
        m = all_use[0]
        w = [w for w in with_wsol if B.get(info(w, m)['ata']) is None][0]
        for lane, kind in (('tpu-direct / staked-rpc', None), ('helius / helius-swqos', 'helius'), ('nozomi', 'nozomi'), ('astralane', 'iris'), ('bolt', 'bolt'), ('landx-fra3', 'landx')):
            targs = [] if kind is None else ['--tip-kind', kind]
            b64, st = tool('--case', 'lane_probe', '--payer', w, '--mint', m, '--slot', slot, '--cu-limit', 90_000, '--cu-price', 400_000, *targs)
            r = sim(b64, post=[info(w, m)['ata']])
            add('3', 'lane_probe', m, w, r, lane=lane, cu_limit=90_000, cu_price=400_000, classified=tool('--classify', err_text(r['err']), *([] if kind is None else ['--tip']))[0], keep_logs=True)
        # the probe at the smallest CU limit the key takes (20,000)
        b64, st = tool('--case', 'lane_probe', '--payer', w, '--mint', m, '--slot', slot, '--cu-limit', 20_000, '--cu-price', 1_000_000)
        add('3', 'lane_probe_cu20k', m, w, sim(b64), lane='tpu-direct / staked-rpc', cu_limit=20_000, cu_price=1_000_000, keep_logs=True)
    # ---- 4. the sells and the close ------------------------------------------------------------------------------------------------
    if '4' in only:
        # holders are mostly bots that sell within seconds: the LONGEST holders of the live Mayhem tokens with the most real SOL (any
        # pool band: the sell's accounts and CU do not depend on the band), their accounts read right before the simulations
        deep = sorted([(m, k) for m, k in toks.items() if k['last'] and k['last']['rtok'] > 0 and last - k['slot'] < 6000], key=lambda x: -x[1]['last']['rsol'])[:8]
        cands = []
        for m in list(dict.fromkeys([m for m, _ in deep] + all_use)):
            ws = [(w, x) for w, x in toks[m]['w'].items() if x['net'] > 0 and x.get('payer') == w and w != AGENT_USER]
            for w, _ in sorted(ws, key=lambda z: z[1]['slot'])[:6]: cands.append((m, w))
        H = accounts([info(w, m)['curve'] for m, w in cands] + [info(w, m)['ata'] for m, w in cands] + [w for m, w in cands])
        ok_n, over_n = 0, 0
        for m, w in cands:
            c = curve_of(H.get(info(w, m)['curve'])); t = tok_of(H.get(info(w, m)['ata'])); v = H.get(w)
            if not c or c['complete'] or not t or t['amount'] == 0 or not v or v['owner'] != SYS or v['lamports'] < 2_000_000: continue
            amt, ata = t['amount'], info(w, m)['ata']
            gross = amt * c['vsol'] // (c['vtok'] + amt)
            kw = dict(amount=amt, cu_limit=120_000, vsol=c['vsol'], vtok=c['vtok'], rsol=c['rsol'], gross=gross, band=band_of(c['vsol']))
            if gross <= c['rsol'] * 0.9 and ok_n < 4:
                b64, _ = tool('--case', 'sell', '--payer', w, '--mint', m, '--amount', amt, '--cu-limit', 120_000, '--cu-price', 375_000)
                add('4', 'sell_close_inside', m, w, sim(b64, post=[ata]), **kw)
                b64, _ = tool('--case', 'sell', '--payer', w, '--mint', m, '--amount', amt, '--cu-limit', 120_000, '--cu-price', 375_000, '--keep')
                add('4', 'sell_keep_account', m, w, sim(b64, post=[ata]), **kw)
                ok_n += 1
            elif gross > c['rsol'] * 1.1 and c['rsol'] > 200_000 and over_n < 2:
                # the sale is worth MORE than the real SOL in the pool: the full sale, then the part the real SOL pays (mh2::sellable)
                b64, _ = tool('--case', 'sell', '--payer', w, '--mint', m, '--amount', amt, '--cu-limit', 120_000, '--cu-price', 375_000, '--keep')
                add('4', 'sell_above_real_sol', m, w, sim(b64, post=[ata]), keep_logs=True, **kw)
                part = int(c['rsol'] * c['vtok'] / (c['vsol'] - c['rsol']) * 0.97)
                b64, _ = tool('--case', 'sell', '--payer', w, '--mint', m, '--amount', part, '--cu-limit', 120_000, '--cu-price', 375_000, '--keep')
                add('4', 'sell_part_real_sol', m, w, sim(b64, post=[ata]), part=part, keep_logs=True, **kw)
                over_n += 1
        n = 0
        for m in all_use:
            for w, _ in empt.get(m, [])[:1]:
                if n >= 3: break
                b64, _ = tool('--case', 'close', '--payer', w, '--mint', m, '--cu-price', 1_000_000)
                add('4', 'close_alone', m, w, sim(b64, post=[info(w, m)['ata']]), cu_limit=20_000)
                n += 1
    # ---- 5. a sell on a completed curve (holders from the tape, read again now) ----------------------------------------------------
    if '5' in only:
        cands = [(m, w) for m in comp_now for w in holders(m, 6)]
        H = accounts([info(w, m)['ata'] for m, w in cands] + [w for m, w in cands])
        n = 0
        for m in comp_now:
            for mm, w in cands:
                if mm != m or n >= 3: continue
                t = tok_of(H.get(info(w, m)['ata'])); v = H.get(w)
                if not t or t['amount'] == 0 or not v or v['owner'] != SYS or v['lamports'] < 2_000_000: continue
                b64, _ = tool('--case', 'sell', '--payer', w, '--mint', m, '--amount', t['amount'], '--cu-limit', 120_000, '--cu-price', 375_000)
                add('5', 'sell_complete_curve', m, w, sim(b64), amount=t['amount'], cu_limit=120_000, curve=cur[m], keep_logs=True)
                n += 1
                break
    # ---- 6. dip64d: the copies with the run's --loaded-data-limit -----------------------------------------------------------------
    if '6' in only:
        LL = 16_777_216
        fresh = '4ACfpUFoaSD9bfPdeu6DBt89gB6ENTeHBXCAi87NhDEE'   # a funded public system account that never traded pump: no WSOL account
        t6 = [m for b in (1, 2, 3) for m in use[b][:2]][:5]
        X = accounts([fresh, info(fresh, t6[0])['wsol_ata']] + [info(fresh, m)['ata'] for m in t6])
        fresh_ok = X.get(fresh) and X[fresh]['owner'] == SYS and X.get(info(fresh, t6[0])['wsol_ata']) is None
        def copy_ll(mint, payer, ll, cu_limit=100_000):
            c = cur[mint]; spend = SIZE[band_of(c['vsol'])]
            a6 = ['--case', 'copy', '--payer', payer, '--mint', mint, '--spend', spend, '--min-out', min_out(c, spend, -0.09), '--deadline', slot + 400, '--cu-limit', cu_limit, '--cu-price', 350_000, '--tip-kind', 'helius', '--tip', 100_000]
            if ll: a6 += ['--ll', ll]
            return tool(*a6)[0], spend
        def go(case, m, w, ll, wallet, **kw):
            b64, spend = copy_ll(m, w, ll)
            return add('6', case, m, w, sim(b64), band=band_of(cur[m]['vsol']), spend=spend, cu_limit=100_000, ll=ll, wallet=wallet, keep_logs=True, **kw)
        # a wallet WITH a WSOL account, on every token; one WITHOUT on two; the brand-new one on two
        for m in t6:
            free = [w for w in with_wsol if B.get(info(w, m)['ata']) is None]
            if free: go('copy_ll', m, free[0], LL, 'wsol')
        for m in t6[:2]:
            fr = [w for w in no_wsol if B.get(info(w, m)['ata']) is None]
            if fr: go('copy_ll', m, fr[0], LL, 'no_wsol')
            if fresh_ok and X.get(info(fresh, m)['ata']) is None: go('copy_ll', m, fresh, LL, 'new')
        m = t6[0]
        w = ([w for w in no_wsol if B.get(info(w, m)['ata']) is None] or [w for w in with_wsol if B.get(info(w, m)['ata']) is None])[0]
        wk = 'no_wsol' if w in no_wsol else 'wsol'
        # the same copy without the instruction (the 64 MiB default); at the engine's floor (13 MiB); at limits that are too small
        go('copy_no_ll', m, w, None, wk)
        go('copy_ll_13MiB', m, w, 13 << 20, wk)
        go('copy_ll_12MiB', m, w, 12 << 20, wk)
        go('copy_ll_8MiB', m, w, 8 << 20, wk)
        # the lane probe's try with the limit, at the real CU limit: still fails at the slot guard
        b64, _ = tool('--case', 'lane_probe', '--payer', w, '--mint', m, '--slot', slot, '--cu-limit', 100_000, '--cu-price', 400_000, '--tip-kind', 'helius', '--ll', LL)
        r = sim(b64)
        add('6', 'lane_probe_ll', m, w, r, cu_limit=100_000, ll=LL, wallet=wk, classified=tool('--classify', err_text(r['err']), '--tip')[0], keep_logs=True)
    res['calls'] = CALLS; res['t1'] = time.time()
    json.dump(res, open(a.out, 'w'), indent=1)
    cus = [e['cu'] for e in res['cases'] if e['item'] == '1' and e['case'] == 'copy' and e['err'] is None]
    if cus: print('copy CU: n %d min %d median %d max %d' % (len(cus), min(cus), statistics.median(cus), max(cus)), file=sys.stderr)
    print('rpc calls: %s' % CALLS, file=sys.stderr)

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58e(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = B58[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s

if __name__ == '__main__': main()
