#!/usr/bin/env python3
"""dip63 part 5: READ-ONLY simulations of the lean try shape on mainnet (the RPC half; the transactions are built by the engine's own
builders: target/release/dip63_sim). Public RPC https://api.mainnet-beta.solana.com (no key), <= 2 requests / second.
Calls: getSlot, getBalance, getSignaturesForAddress, getTransaction, getAccountInfo, getTokenAccountsByOwner, simulateTransaction
(sigVerify false, replaceRecentBlockhash true). Nothing is signed, nothing is sent. Fee payer = our AMS wallet's PUBLIC key.
usage: python3 -I sim63.py [--mint MINT] [--out sim_results.json]"""
import json, time, urllib.request, sys, os, struct, base64, subprocess, argparse, hashlib

U = "https://api.mainnet-beta.solana.com"
HERE = os.path.dirname(os.path.abspath(__file__))
BIN = "/home/it/sniper-dip63/target/release/dip63_sim"
PAYER = "EPykqBmDben82cergeTnyhu78ernNeoJ3nhFFRnQYK4x"
PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P"
T22 = "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"
LH = "L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95"
_last = [0.0]

def rpc(m, p, tries=6):
    for i in range(tries):
        dt = time.time() - _last[0]
        if dt < 0.55: time.sleep(0.55 - dt)
        _last[0] = time.time()
        try:
            req = urllib.request.Request(U, json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode(), {"Content-Type": "application/json"})
            r = json.load(urllib.request.urlopen(req, timeout=40))
            if 'error' in r:
                if r['error'].get('code') == -32015: return None   # a transaction version this RPC does not serve: skip it
                print('  rpc error', m, str(r['error'])[:200]); time.sleep(2 + 2 * i); continue
            return r.get('result')
        except Exception as e:
            print('  retry', m, type(e).__name__, str(e)[:80]); time.sleep(3 + 3 * i)
    return None

def build(case, mint, **kw):
    a = [BIN, '--case', case, '--payer', PAYER, '--mint', mint]
    for k, v in kw.items(): a += ['--' + k.replace('_', '-'), str(v)]
    r = subprocess.run(a, capture_output=True, text=True)
    if r.returncode != 0: raise SystemExit('dip63_sim failed: ' + r.stderr)
    return r.stdout.strip(), r.stderr.strip()

def info(mint):
    return json.loads(subprocess.run([BIN, '--info', '--payer', PAYER, '--mint', mint], capture_output=True, text=True, check=True).stdout)

def curve_state(curve):
    v = (rpc('getAccountInfo', [curve, {"encoding": "base64", "commitment": "processed"}]) or {}).get('value')
    if not v: return None
    d = base64.b64decode(v['data'][0])
    vt, vs, rt, rs, sup = struct.unpack_from('<QQQQQ', d, 8)
    complete = d[48]
    creator = d[49:81]
    mayhem = d[81] if len(d) > 81 else None
    return {'vtok': vt, 'vsol': vs, 'rtok': rt, 'rsol': rs, 'complete': complete, 'mayhem': mayhem, 'len': len(d), 'owner': v['owner']}

def quote(cs, spend):
    x = spend / 1.0125
    return int(cs['vtok'] * x / (cs['vsol'] + x))

def tok_acct(b64data):
    d = base64.b64decode(b64data)
    amt = struct.unpack_from('<Q', d, 64)[0]
    dtag = struct.unpack_from('<I', d, 72)[0]
    deleg = d[76:108] if dtag == 1 else None
    damt = struct.unpack_from('<Q', d, 121)[0]
    return {'amount': amt, 'delegate': b58e(deleg) if deleg else None, 'delegated_amount': damt, 'state': d[108], 'len': len(d)}

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58e(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = B58[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s

RES = {'payer': PAYER, 'rpc': U, 'cases': []}
QUIET = False

def sim(name, b64, desc, want, accounts=None):
    cfg = {"sigVerify": False, "replaceRecentBlockhash": True, "encoding": "base64", "commitment": "processed"}
    if accounts: cfg["accounts"] = {"addresses": accounts, "encoding": "base64"}
    r = rpc('simulateTransaction', [b64, cfg]) or {}
    v = r.get('value') or {}
    ctx = (r.get('context') or {}).get('slot')
    err, cu, logs = v.get('err'), v.get('unitsConsumed'), v.get('logs') or []
    accs = []
    for a in (v.get('accounts') or []):
        accs.append(tok_acct(a['data'][0]) if a and a.get('data') and len(base64.b64decode(a['data'][0])) >= 165 else None)
    keep = [l for l in logs if ('L2TEx' in l or 'Instruction:' in l or 'rror' in l or 'failed' in l or 'consumed' in l or 'custom' in l.lower())]
    print('\n== %s (slot %s)\n   %s\n   err: %s | CU %s | expected: %s' % (name, ctx, desc, json.dumps(err), cu, want))
    for l in keep[-16:]: print('   ' + l[:170])
    if accs: print('   post-state:', json.dumps(accs))
    c = {'case': name, 'desc': desc, 'want': want, 'slot': ctx, 'err': err, 'cu': cu, 'b64': b64, 'logs': logs, 'post': accs}
    RES['cases'].append(c)
    return c

def find_token():
    """a real, ACTIVE pump.fun token: a buy on the pump program seen in the newest signatures, curve not complete, not Mayhem,
    with a few trades in the last minutes (not one every slot: the round trip needs the curve unchanged between two simulations)"""
    sigs = rpc('getSignaturesForAddress', [PUMP, {"limit": 200, "commitment": "confirmed"}]) or []
    seen, cands = set(), []
    for s in sigs[::-1] if QUIET else sigs:
        if s.get('err') is not None or len(cands) >= (20 if QUIET else 12): continue
        t = rpc('getTransaction', [s['signature'], {"encoding": "json", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}])
        if not t: continue
        for b in (t['meta'].get('postTokenBalances') or []):
            m = b.get('mint', '')
            if m.endswith('pump') and b.get('programId') == T22 and m not in seen:
                seen.add(m); cands.append(m)
    print('candidate mints:', len(cands))
    best = None
    for m in cands:
        inf = info(m)
        cs = curve_state(inf['curve'])
        if not cs or cs['owner'] != PUMP or cs['complete'] or cs['mayhem'] or not (30e9 <= cs['vsol'] <= 85e9):
            print('  %s: skip (%s)' % (m[:8], 'no curve' if not cs else 'complete' if cs['complete'] else 'mayhem' if cs['mayhem'] else 'vsol %.2f (not a SOL curve in range)' % (cs['vsol'] / 1e9) if cs['owner'] == PUMP else cs['owner'][:6])); continue
        ss = rpc('getSignaturesForAddress', [inf['curve'], {"limit": 100, "commitment": "confirmed"}]) or []
        now = time.time(); bts = [x.get('blockTime') or 0 for x in ss]
        n2 = sum(1 for b in bts if now - b < 120); n10 = sum(1 for b in bts if now - b < 600)
        print('  %s: vsol %.2f rsol %.3f | trades last 2 min %d, last 10 min %d' % (m[:8], cs['vsol'] / 1e9, cs['rsol'] / 1e9, n2, n10))
        if n10 >= 1 and cs['rsol'] > 200_000_000:
            score = n2 if QUIET else abs(n2 - 3)
            if best is None or score < best[0]: best = (score, m, n2, n10)
    if not best: raise SystemExit('no suitable active token among the candidates: run again')
    return best[1]

def main():
    ap = argparse.ArgumentParser(); ap.add_argument('--mint'); ap.add_argument('--out', default=os.path.join(HERE, 'sim_results.json'))
    ap.add_argument('--roundtrip-only', action='store_true', help='only case (2), on a QUIET token (the curve must not move between two simulations)')
    ap.add_argument('--survey', type=int, default=0, help='the lean try\'s CU (filled and 6042) on N live tokens')
    ap.add_argument('--recheck', help='MINT,MINT,...: a filled lean try at its real CU limit (--cu) after the setup, per mint')
    ap.add_argument('--cu', type=int, default=66000)
    a = ap.parse_args()
    if a.recheck: return recheck(a)
    if a.roundtrip_only: return roundtrip_only(a)
    if a.survey: return survey(a)
    slot = rpc('getSlot', [{"commitment": "processed"}])
    bal = (rpc('getBalance', [PAYER, {"commitment": "processed"}]) or {}).get('value')
    print('slot %s, our wallet %s balance %.4f SOL' % (slot, PAYER[:8], (bal or 0) / 1e9))
    RES['slot0'] = slot; RES['balance'] = bal
    # (4) the deployed Lighthouse program: its program-data account and the hash of its bytes
    pa = rpc('getAccountInfo', [LH, {"encoding": "base64"}])['value']
    pd = base64.b64decode(pa['data'][0])
    pdaddr = b58e(pd[4:36])
    pdv = rpc('getAccountInfo', [pdaddr, {"encoding": "base64"}])['value']
    pdd = base64.b64decode(pdv['data'][0])
    dslot = struct.unpack_from('<Q', pdd, 4)[0]
    auth = b58e(pdd[13:45]) if pdd[12] == 1 else None
    elf = pdd[45:]
    RES['lighthouse'] = {'program': LH, 'owner': pa['owner'], 'executable': pa['executable'], 'programdata': pdaddr, 'deploy_slot': dslot, 'upgrade_authority': auth,
                         'data_len': len(elf), 'sha256_data': hashlib.sha256(elf).hexdigest(), 'sha256_elf_trimmed': hashlib.sha256(elf.rstrip(b'\0')).hexdigest(),
                         'elf_trimmed_len': len(elf.rstrip(b'\0'))}
    print('Lighthouse:', json.dumps(RES['lighthouse']))
    # our Token-2022 accounts (a live-curve token we already hold an account of lets a lean try run ALONE at its own CU limit)
    ta = rpc('getTokenAccountsByOwner', [PAYER, {"programId": T22}, {"encoding": "jsonParsed", "commitment": "processed"}]) or {}
    held = []
    for x in ta.get('value') or []:
        inf = x['account']['data']['parsed']['info']
        held.append({'acct': x['pubkey'], 'mint': inf['mint'], 'amount': inf['tokenAmount']['amount'], 'delegate': inf.get('delegate')})
    RES['held_t22'] = held
    print('our Token-2022 accounts:', len(held))
    mint = a.mint or find_token()
    inf = info(mint); RES['mint'] = mint; RES['info'] = inf
    print('TOKEN', mint, '| curve', inf['curve'], '| our account', inf['ata'])
    acc = rpc('getAccountInfo', [inf['ata'], {"encoding": "base64", "commitment": "processed"}])
    print('our token account exists before:', bool(acc and acc.get('value')))
    wsol = rpc('getAccountInfo', [inf['wsol_ata'], {"encoding": "base64", "commitment": "processed"}])
    RES['wsol_ata_exists'] = bool(wsol and wsol.get('value')); print('our WSOL account exists:', RES['wsol_ata_exists'])
    spend = 10_000_000
    def fresh():
        cs = curve_state(inf['curve']); s = rpc('getSlot', [{"commitment": "processed"}]); return cs, s
    cs, s = fresh(); RES['curve0'] = cs
    dl = s + 150
    # (0) the engine's SETUP tx (CU 60,000, top price, deadline, the two idempotent creates; setup lane staked-rpc: no tip)
    sim('setup_tx', build('setup_tx', mint, cu_price=600_000, deadline=s + 8 + 100)[0], "the engine's setup tx: presend_lean::setup_tx_ixs (CU limit 60,000, price 600,000, deadline, 2 idempotent creates, no tip)", 'success, CU < 60,000')
    s0 = sim('setup_only', build('setup_only', mint)[0], 'the two idempotent creates alone (no compute-budget ix)', 'success: the creates\' CU')
    # (1) the marker check after a buy + Approve -> FAIL at the check; without the Approve -> pass
    sim('check_after_approve', build('check_after_approve', mint, spend=spend, min_out=1)[0], 'CU 400k, setup, buy 0.01 SOL min_out 1, Approve(MARKER, 1), Lighthouse delegate == None', 'FAIL at instruction 5 (Lighthouse 6001)')
    sim('check_no_approve', build('check_no_approve', mint, spend=spend, min_out=1)[0], 'CU 400k, setup, buy 0.01 SOL min_out 1, Lighthouse delegate == None', 'success')
    # (2) buy + Approve + sell of the whole balance + CloseAccount (the balance from a buy_only post-state right before)
    for k in range(8):
        b = sim('buy_only', build('buy_only', mint, spend=spend, min_out=1)[0], 'CU 400k, setup, buy (its post-state = the tokens one buy gives now)', 'success', accounts=[inf['ata']])
        amt = (b['post'][0] or {}).get('amount') if b['post'] else None
        if not amt: continue
        k1 = sim('sell_keep', build('sell_keep', mint, spend=spend, min_out=1, amount=amt)[0], 'CU 400k, setup, buy, Approve, sell of the whole balance %d (post-state of our account)' % amt, 'success; delegate MARKER still set, amount 0', accounts=[inf['ata']])
        rc = sim('roundtrip_close', build('roundtrip_close', mint, spend=spend, min_out=1, amount=amt)[0], 'CU 400k, setup, buy, Approve, sell %d (whole balance), CloseAccount' % amt, 'success (close with a delegate set)', accounts=[inf['ata']])
        sc = sim('sell_then_check', build('sell_then_check', mint, spend=spend, min_out=1, amount=amt)[0], 'CU 400k, setup, buy, Approve, sell %d, Lighthouse delegate == None' % amt, 'FAIL at instruction 6 (the delegate survived the sell)')
        if k1['err'] is None and rc['err'] is None: break
        print('   the curve moved between the simulations (or another failure): again')
    # (3) a full lean try after the setup (fills) and one whose min_out is too high (6042)
    cs, s = fresh(); q = quote(cs, spend)
    lt = dict(spend=spend, cu_price=90_000, deadline=s + 150, tip_kind='flash-block', ll=16777216)
    sim('lean_after_setup', build('lean_after_setup', mint, min_out=q // 2, cu_limit=400_000, **lt)[0], 'setup, then ONE LEAN TRY (CU limit 400k to measure; price 90k; min_out half the quote %d; flashblock tip; 16 MiB limit)' % (q // 2), 'success; CU - setup_only CU = the lean try')
    cs, s = fresh(); q = quote(cs, spend)
    sim('lean_after_setup_60k', build('lean_after_setup', mint, min_out=q // 2, cu_limit=60_000 + (s0['cu'] or 0), **dict(lt, deadline=s + 150))[0], 'the same at CU limit 60,000 + the setup\'s %s (the lean try under its real 60,000)' % s0['cu'], 'success')
    cs, s = fresh(); q = quote(cs, spend)
    sim('lean_6042', build('lean_after_setup', mint, min_out=q * 50, cu_limit=400_000, **dict(lt, deadline=s + 150))[0], 'setup, then a lean try with min_out 50 x the quote (%d)' % (q * 50), 'FAIL at instruction 6 = the lean buy, Custom 6042')
    # (5) the v3 try + marker set (a lean window before its setup landed) and today's v3 try, at 110,000 and at the lean profile's 60,000
    for cul in (110_000, 60_000):
        cs, s = fresh(); q = quote(cs, spend)
        sim('v3_marker_%d' % cul, build('v3_marker', mint, spend=spend, min_out=q // 2, cu_limit=cul, cu_price=90_000, deadline=s + 150, tip_kind='flash-block', ll=16777216)[0],
            'v3 try (non-idempotent ATA create, WSOL create, buy) + Approve(MARKER) + tip + 16 MiB limit, CU limit %d' % cul, 'success' if cul > 100_000 else '?')
    cs, s = fresh(); q = quote(cs, spend)
    sim('v3_base_110000', build('v3_base', mint, spend=spend, min_out=q // 2, cu_limit=110_000, cu_price=50_000, deadline=s + 150, tip_kind='flash-block', ll=16777216)[0],
        "today's v3 try (base), CU limit 110,000", 'success (r123 measured 82.7k filled)')
    # a lean try ALONE on a live-curve token whose account we already hold (no setup in the same tx): its CU at the real 60,000 limit
    for h in held:
        hi = info(h['mint']); hc = curve_state(hi['curve'])
        if not hc or hc['complete'] or hc['owner'] != PUMP or h['delegate']: continue
        s = rpc('getSlot', [{"commitment": "processed"}]); q = quote(hc, spend)
        RES['held_live'] = {'mint': h['mint'], 'curve': hc}
        sim('lean_alone_60k', build('lean_alone', h['mint'], spend=spend, min_out=q // 2, cu_limit=60_000, cu_price=90_000, deadline=s + 150, tip_kind='flash-block', ll=16777216)[0],
            'ONE LEAN TRY alone at CU limit 60,000 on %s (our account exists)' % h['mint'][:8], 'success')
        break
    json.dump(RES, open(a.out, 'w'), indent=1)
    print('\nwritten', a.out)

def roundtrip_only(a):
    global QUIET
    QUIET = True
    slot = rpc('getSlot', [{"commitment": "processed"}]); RES['slot0'] = slot
    mint = a.mint or find_token()
    inf = info(mint); RES['mint'] = mint; RES['info'] = inf
    print('QUIET TOKEN', mint, '| curve', inf['curve'], '| our account', inf['ata'])
    spend = 10_000_000
    for k in range(12):
        b = sim('buy_only', build('buy_only', mint, spend=spend, min_out=1)[0], 'CU 400k, setup, buy (its post-state = the tokens one buy gives now)', 'success', accounts=[inf['ata']])
        amt = (b['post'][0] or {}).get('amount') if b['post'] else None
        if not amt: continue
        rc = sim('roundtrip_close', build('roundtrip_close', mint, spend=spend, min_out=1, amount=amt)[0], 'CU 400k, setup, buy, Approve(MARKER), sell %d (the whole balance), CloseAccount' % amt, 'success (close with a delegate set)', accounts=[inf['ata']])
        sc = sim('sell_then_check', build('sell_then_check', mint, spend=spend, min_out=1, amount=amt)[0], 'CU 400k, setup, buy, Approve, sell %d (the whole balance), Lighthouse delegate == None' % amt, 'FAIL at instruction 6 (Custom 6001: the delegate survived the sell)')
        k1 = sim('sell_keep', build('sell_keep', mint, spend=spend, min_out=1, amount=amt)[0], 'CU 400k, setup, buy, Approve, sell %d (the whole balance): post-state of our account' % amt, 'success; amount 0, delegate MARKER, delegated_amount 1', accounts=[inf['ata']])
        ok = rc['err'] is None and sc['err'] == {"InstructionError": [6, {"Custom": 6001}]} and k1['err'] is None and k1['post'] and k1['post'][0] and k1['post'][0]['amount'] == 0
        if ok: RES['roundtrip_ok'] = True; break
        print('   the curve moved between the simulations: again')
    json.dump(RES, open(a.out, 'w'), indent=1)
    print('\nwritten', a.out)

def survey(a):
    """the lean try's CU across many live SOL-curve tokens (the pump buy's CU differs per token: its PDA bump searches): per token the
    creates alone, the creates + a filled lean try (CU limit 400k), the creates + a 6042 lean try; lean = the difference. The tokens: the
    newest creates of the local collector tape (launches.jsonl, read-only), their curves read in batches (getMultipleAccounts)"""
    import glob
    run = sorted(d for d in glob.glob('/data/tapes/collect/run_2026*') if os.path.isdir(d))[-1]
    lines = open(run + '/launches.jsonl').read().splitlines()[-1500:]
    cands = []
    for l in lines[::-1]:
        try: j = json.loads(l)
        except Exception: continue
        if j.get('err') is None and j.get('mint', '').endswith('pump') and j.get('bonding_curve'): cands.append((j['mint'], j['bonding_curve']))
    picked = []
    for k in range(0, min(len(cands), 600), 100):
        part = cands[k:k + 100]
        vs = (rpc('getMultipleAccounts', [[c for _, c in part], {"encoding": "base64", "commitment": "processed"}]) or {}).get('value') or []
        for (m, c), v in zip(part, vs):
            if not v or v['owner'] != PUMP: continue
            d = base64.b64decode(v['data'][0])
            vt, vsol = struct.unpack_from('<QQ', d, 8)
            if d[48] or (len(d) > 81 and d[81]) or not (30e9 <= vsol <= 85e9): continue
            picked.append((m, {'vtok': vt, 'vsol': vsol}))
        if len(picked) >= a.survey: break
    print('survey: %d candidate creates, %d live SOL curves (not complete, not Mayhem) picked' % (len(cands), len(picked[:a.survey])))
    rows = []
    s0 = rpc('getSlot', [{"commitment": "processed"}])
    for n, (m, cs) in enumerate(picked[:a.survey]):
        if n % 5 == 4: s0 = rpc('getSlot', [{"commitment": "processed"}])
        q = quote(cs, 10_000_000)
        lt = dict(spend=10_000_000, cu_price=90_000, deadline=s0 + 150, tip_kind='flash-block', ll=16777216)
        so = sim('survey_setup_only', build('setup_only', m)[0], m, 'success')
        lf = sim('survey_lean_fill', build('lean_after_setup', m, min_out=q // 4, cu_limit=400_000, **lt)[0], m, 'success')
        lx = sim('survey_lean_6042', build('lean_after_setup', m, min_out=q * 50, cu_limit=400_000, **lt)[0], m, '6042 at 6')
        if so['err'] is None and lf['err'] is None and so['cu'] and lf['cu']:
            rows.append({'mint': m, 'vsol': cs['vsol'], 'setup': so['cu'], 'lean_fill': lf['cu'] - so['cu'],
                         'lean_6042': (lx['cu'] - so['cu']) if lx['cu'] and lx['err'] == {"InstructionError": [6, {"Custom": 6042}]} else None})
            print('SURVEY', json.dumps(rows[-1]))
        else: print('SURVEY skip', m, so['err'], lf['err'])
    RES['survey'] = rows
    f = sorted(r['lean_fill'] for r in rows); x = sorted(r['lean_6042'] for r in rows if r['lean_6042'])
    if f: print('LEAN FILLED CU over %d tokens: min %d median %d max %d | over 60,000: %d' % (len(f), f[0], f[len(f) // 2], f[-1], sum(1 for v in f if v > 60_000)))
    if x: print('LEAN 6042 CU: min %d median %d max %d' % (x[0], x[len(x) // 2], x[-1]))
    json.dump(RES, open(a.out, 'w'), indent=1)
    print('\nwritten', a.out)

def recheck(a):
    """the r124 profile's lean CU limit on the tokens that needed the most: setup_only, then the setup + a filled lean try whose OWN CU limit
    is --cu (the tx's single SetComputeUnitLimit = --cu + the setup's measured CU) -> must succeed"""
    for m in a.recheck.split(','):
        inf = info(m); cs = curve_state(inf['curve'])
        if not cs or cs['complete']: print('skip', m, cs); continue
        s0 = rpc('getSlot', [{"commitment": "processed"}]); q = quote(cs, 10_000_000)
        so = sim('recheck_setup_only', build('setup_only', m)[0], m, 'success')
        lt = dict(spend=10_000_000, cu_price=90_000, deadline=s0 + 150, tip_kind='flash-block', ll=16777216)
        lf = sim('recheck_lean_%d' % a.cu, build('lean_after_setup', m, min_out=q // 4, cu_limit=a.cu + (so['cu'] or 0), **lt)[0],
                 '%s: the lean try at its CU limit %d (+ the setup %s)' % (m, a.cu, so['cu']), 'success')
        print('RECHECK', m, 'lean CU', (lf['cu'] or 0) - (so['cu'] or 0), 'err', lf['err'])
    json.dump(RES, open(a.out, 'w'), indent=1)
    print('\nwritten', a.out)

if __name__ == '__main__': main()
