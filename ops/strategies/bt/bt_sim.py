#!/usr/bin/env python3
"""dip57 BT, the free pre-live check: are the ENGINE'S OWN BT try (limit = curve <= 0.96 x the close, slot deadline) and sell ACCEPTED
on a live standard pump curve?
READ-ONLY: getSignaturesForAddress / getTransaction / getAccountInfo / getBalance / getTokenAccountsByOwner / getSlot /
simulateTransaction (sigVerify false, replaceRecentBlockhash true). Nothing is signed, nothing is sent. constant-k node only,
<= 1 request / second; the token is never printed. The transactions are built by target/debug/bt_sim (the engine's builders).
usage: bt_sim.py [--bin PATH]   -> prints the cases, writes bt_sim_result.json beside this file (git-ignored there; the kept copy:
                                   testdata/bt/bt_sim_result.json)"""
import json, time, urllib.request, os, sys, struct, base64, subprocess, argparse
HERE = os.path.dirname(os.path.abspath(__file__))
TOK = open('/home/it/.config/sniper/ck_token').read().strip()
def _url():
    src = open('/home/it/sniper-studies/sniper-plan1110/w3qvu/rpc_nontape.py').read()
    i = src.index("U='") + 3
    return src[i:src.index("'", i)] + TOK
U = _url()
B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
def b58e(b):
    n = int.from_bytes(b, 'big'); s = ''
    while n: n, r = divmod(n, 58); s = B58[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s
NREQ = [0]
def rpc(m, p):
    for i in range(5):
        time.sleep(1.05); NREQ[0] += 1
        try:
            r = json.load(urllib.request.urlopen(urllib.request.Request(U, json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode(), {"Content-Type": "application/json"}), timeout=40))
            if 'error' in r: print('  rpc error', str(r['error'])[:160]); continue
            return r.get('result')
        except Exception as e:
            print('  retry', type(e).__name__); time.sleep(3)
# wallets that trade young pump tokens all day (public addresses of known dip bots): their newest trade names a live token
BOTS = ['haqq6qnVBCZt97amh9VUFZRFCkD6NJxoYifacCuqqqq', '9pQQc1xyqwPzYdHztDHEYkgNucYWSQsZTrzNRzdCrRdN', '8PgC4ngpx6zUG3KFQAQHqSeePDFA7kGyEaA2yMoZ4HUk']
# our AMS wallet's PUBLIC address (program/snipe-guard COMPILED[0]; a public key, no secret is read anywhere)
OURS = b58e(bytes([0xcb, 0x64, 0x85, 0x91, 0x40, 0xb2, 0x4d, 0x3e, 0x1f, 0xfa, 0xca, 0x5d, 0x10, 0xd4, 0x6f, 0x30, 0x77, 0x13, 0x42, 0x19, 0x8b, 0x25, 0x39, 0x49, 0x53, 0x04, 0x48, 0x7c, 0xb1, 0x3b, 0xf5, 0x4e]))
T22 = 'TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb'
SPEND = 350_000_000; FEE = 0.0125
def sim(b64):
    v = (rpc('simulateTransaction', [b64, {"sigVerify": False, "replaceRecentBlockhash": True, "encoding": "base64", "commitment": "processed"}]) or {}).get('value') or {}
    return v.get('err'), v.get('unitsConsumed'), v.get('logs') or []
def main():
    ap = argparse.ArgumentParser(); ap.add_argument('--bin', default=os.path.join(HERE, '../../../target/debug/bt_sim')); ap.add_argument('--mint', default='')
    a = ap.parse_args()
    build = lambda *x: subprocess.run([a.bin, *map(str, x)], capture_output=True, text=True, check=True).stdout.strip()
    # 1. a live standard-curve token: the newest pump mint a dip bot traded
    cands = [a.mint] if a.mint else []
    for bot in BOTS:
        if len(cands) >= 3: break
        for s in rpc('getSignaturesForAddress', [bot, {"limit": 4}]) or []:
            if s.get('err') is not None: continue
            t = rpc('getTransaction', [s['signature'], {"encoding": "json", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}])
            if not t: continue
            for b in t['meta'].get('postTokenBalances') or []:
                if b['mint'].endswith('pump') and b['mint'] not in cands: cands.append(b['mint'])
            if len(cands) >= 3: break
    assert cands, 'no token found'
    tok = None
    for mint in cands:
        curve = build('--curve', '--mint', mint)
        acc = rpc('getMultipleAccounts', [[curve, mint], {"encoding": "base64", "commitment": "processed"}])['value']
        if not acc[0] or not acc[1]: print('token %s: no bonding curve account' % mint[:8]); continue
        d = base64.b64decode(acc[0]['data'][0])
        vtok, vsol, rtok, rsol, supply = struct.unpack_from('<QQQQQ', d, 8); complete = d[48]; creator = b58e(d[49:81])
        k = vsol * vtok / 3.219e25
        print('token %s: bonding curve %s, virtual SOL %.4f, virtual tokens %d, k / 3.219e25 = %.6f, complete %d, mint program %s, creator %s' % (mint, curve[:8], vsol / 1e9, vtok, k, complete, acc[1]['owner'][:8], creator[:8]))
        if complete or abs(k - 1) > 1e-3 or acc[1]['owner'] != T22 or vsol >= 100e9: print('  not a live standard create_v2 curve: next'); continue
        tok = (mint, curve, creator); break
    assert tok, 'no live standard curve among the candidates'
    mint, curve, creator = tok
    # 2. the payer: a funded PUBLIC address without a token account of this mint (a simulation needs no signature)
    payer = None
    for cand in [OURS, '8qtTJ6UPTw2gWwxrJtCjxFU8drkPRDeENZ6e9Af9QxXT', 'FMN9nz2fs1X9XEVLi58VtQoJfsX75pySEsmvDQaTu25X'] + BOTS:
        bal = (rpc('getBalance', [cand, {"commitment": "processed"}]) or {}).get('value', 0)
        has = (rpc('getTokenAccountsByOwner', [cand, {"mint": mint}, {"encoding": "base64", "commitment": "processed"}]) or {}).get('value') or []
        print('payer candidate %s: %.4f SOL, token accounts of this mint: %d' % (cand[:8], bal / 1e9, len(has)))
        if bal > SPEND + 60_000_000 and not has: payer = cand; break
    assert payer, 'no funded payer without an account of this mint'
    slot = rpc('getSlot', [{"commitment": "processed"}])
    res = {'mint': mint, 'creator': creator, 'payer': payer, 'slot': slot, 'spend': SPEND, 'cases': []}
    def fresh():
        d = base64.b64decode(rpc('getAccountInfo', [curve, {"encoding": "base64", "commitment": "processed"}])['value']['data'][0])
        vt, vs = struct.unpack_from('<QQ', d, 8)
        return vs, vt
    def try_tx(ref_vsol, ref_vtok, deadline, *extra):
        out = build('--payer', payer, '--mint', mint, '--creator', creator, '--spend', SPEND, '--deadline', deadline, '--ref-vsol', ref_vsol, '--ref-vtok', ref_vtok, *extra).split()
        return out[0], int(out[1]), int(out[2])
    def case(name, b64, want, **kw):
        err, cu, logs = sim(b64)
        keep = [l for l in logs if ('6EF8' in l or 'L2TEx' in l or 'Instruction: BuyExact' in l or 'Instruction: Sell' in l or 'rror' in l or 'Left' in l or 'Right' in l) and 'invoke [2]' not in l]
        print('\n== %s\n   err: %s | CU %s | expected: %s' % (name, json.dumps(err), cu, want))
        for l in keep[-10:]: print('   ' + l[:170])
        res['cases'].append(dict({'case': name, 'err': err, 'cu': cu, 'logs': logs, 'want': want}, **kw))
    # A. THE BT TRY THAT SHOULD FILL: the curve stands under the limit. Reference (the "close") = the curve now moved 6% up on the same
    #    constant product: its limit level 0.96 x reference = 1.0176 x the curve now, so the curve IS at / under the limit
    vs, vt = fresh(); kk = vs * vt
    rv = int(vs * 1.06); rt = int(kk / rv)
    b64, mo, lv = try_tx(rv, rt, slot + 150)
    x = SPEND / (1 + FEE); quote = int(vt * x / (vs + x))
    case('BT TRY that should fill: 0.35 SOL, reference %.4f SOL (the curve now %.4f = 0.943 x it, under the limit level %.4f), min-out %d (the quote now %d), deadline slot + 150' % (rv / 1e9, vs / 1e9, lv / 1e9, mo, quote), b64, 'no error',
         ref_vsol=rv, ref_vtok=rt, vsol=vs, vtok=vt, min_out=mo, lim_vsol=lv, quote=quote)
    # B. THE BT TRY WITH NO DUMP: the reference = the curve now; its limit level is 4% under it -> pump's slippage error 6042
    vs, vt = fresh()
    b64, mo, lv = try_tx(vs, vt, slot + 150)
    x = SPEND / (1 + FEE); quote = int(vt * x / (vs + x))
    case('BT TRY whose limit is not met (no dump): reference = the curve now %.4f SOL, limit level %.4f, min-out %d against a quote of %d' % (vs / 1e9, lv / 1e9, mo, quote), b64,
         'Custom 6042 at the pump buy (slippage: fewer tokens than min-out) unless the curve fell 4% in the second since the read', ref_vsol=vs, ref_vtok=vt, vsol=vs, vtok=vt, min_out=mo, lim_vsol=lv, quote=quote)
    # C. THE SLOT DEADLINE: the fill case with a deadline in the past -> the Lighthouse guard fails first
    b64, mo, lv = try_tx(rv, rt, slot - 50)
    case('BT TRY with its slot deadline passed (deadline slot - 50)', b64, 'the Lighthouse assertion fails (instruction 2)', min_out=mo)
    # D. OUR OWN ROUND TRIP in one transaction: the try that fills, then the engine's sell of the tokens the buy guaranteed (its min-out)
    vs, vt = fresh(); kk = vs * vt
    rv = int(vs * 1.06); rt = int(kk / rv)
    b64, mo, lv = try_tx(rv, rt, slot + 150, '--roundtrip', '--amount', 'min', '--min-sol', 0, '--cu-limit', 250000)
    case('ROUND TRIP: the BT try, then the engine\'s sell of %d raw tokens (the try\'s min-out), min SOL 0' % mo, b64, 'no error', min_out=mo, vsol=vs)
    b64, mo, lv = try_tx(rv, rt, slot + 150, '--roundtrip', '--amount', 'min', '--min-sol', 1000 * 10**9, '--cu-limit', 250000)
    case('ROUND TRIP with a sell min SOL it cannot reach (1,000 SOL)', b64, 'pump\'s sell slippage error at instruction 6', min_out=mo)
    res['requests'] = NREQ[0]
    json.dump(res, open(os.path.join(HERE, 'bt_sim_result.json'), 'w'), indent=1)
    print('\n%d read-only requests' % NREQ[0])
if __name__ == '__main__': main()
