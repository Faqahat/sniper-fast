#!/usr/bin/env python3
"""dip55 MH1 LIVE, the free pre-live check: are the ENGINE'S OWN buy try and sell ACCEPTED on a live Mayhem curve?
READ-ONLY: getSignaturesForAddress / getTransaction / getAccountInfo / getTokenLargestAccounts / getSlot / simulateTransaction
(sigVerify false, replaceRecentBlockhash true). Nothing is signed, nothing is sent. constant-k node only, <= 1 request / second; the
token is never printed. The transactions are built by target/debug/mh1_sim (the engine's builders).
usage: mh1_sim.py [--payer PUBKEY] [--bin PATH]      -> prints the three cases, writes mh1_sim_result.json beside this file (git-ignored there; the kept copy: testdata/mh1/mh1_sim_result.json)"""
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
def rpc(m, p):
    for i in range(5):
        time.sleep(1.05)
        try:
            r = json.load(urllib.request.urlopen(urllib.request.Request(U, json.dumps({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}).encode(), {"Content-Type": "application/json"}), timeout=40))
            if 'error' in r: print('  rpc error', str(r['error'])[:160]); continue
            return r.get('result')
        except Exception as e:
            print('  retry', type(e).__name__); time.sleep(3)
AGENT_SIGNER = 'Gygj9QQby4j2jryqyqBHvLP7ctv2SaANgh4sCb69BUpA'; AGENT_USER = 'BwWK17cbHxwWBKZkUYvzxLcNQ1YVyaFezduWbtm2de6s'
MAYHEM = 'MAyhSmzXzV1pTf7LsNkrNwkWKTo4ougAJ1PPg47MD4e'
# our AMS wallet's PUBLIC address (program/snipe-guard COMPILED[0]; a public key, no secret is read anywhere)
OURS = b58e(bytes([0xcb, 0x64, 0x85, 0x91, 0x40, 0xb2, 0x4d, 0x3e, 0x1f, 0xfa, 0xca, 0x5d, 0x10, 0xd4, 0x6f, 0x30, 0x77, 0x13, 0x42, 0x19, 0x8b, 0x25, 0x39, 0x49, 0x53, 0x04, 0x48, 0x7c, 0xb1, 0x3b, 0xf5, 0x4e]))
def sim(b64):
    v = (rpc('simulateTransaction', [b64, {"sigVerify": False, "replaceRecentBlockhash": True, "encoding": "base64", "commitment": "processed"}]) or {}).get('value') or {}
    return v.get('err'), v.get('unitsConsumed'), v.get('logs') or []
def main():
    ap = argparse.ArgumentParser(); ap.add_argument('--payer', default=OURS); ap.add_argument('--bin', default=os.path.join(HERE, '../../../target/debug/mh1_sim'))
    a = ap.parse_args()
    build = lambda *x: subprocess.run([a.bin, *map(str, x)], capture_output=True, text=True, check=True).stdout.strip()
    # a Mayhem token the agent traded just now
    sg = rpc('getSignaturesForAddress', [AGENT_SIGNER, {"limit": 5}]) or []
    mint = None
    for s in sg:
        if s.get('err') is not None: continue
        t = rpc('getTransaction', [s['signature'], {"encoding": "json", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}])
        if not t: continue
        k = t['transaction']['message']['accountKeys']
        tb = [b for b in t['meta'].get('postTokenBalances') or [] if b.get('owner') == AGENT_USER]
        if tb: mint = tb[0]['mint']; break
    assert mint, 'no agent trade found'
    print('Mayhem token (the agent traded it at slot %s): %s' % (s['slot'], mint))
    probe = build('--payer', a.payer, '--mint', mint, '--spend', 57000000, '--min-out', 1, '--deadline', 1)
    # the bonding curve = account 5 of the pump buy: read it from the built message instead of deriving it here
    raw = base64.b64decode(probe)
    curve = None
    la = rpc('getTokenLargestAccounts', [mint, {"commitment": "processed"}])['value']
    accs = rpc('getMultipleAccounts', [[x['address'] for x in la[:20]], {"encoding": "jsonParsed", "commitment": "processed"}])['value']
    owners = [(x['address'], y['data']['parsed']['info']['owner'], int(x['amount'])) for x, y in zip(la[:20], accs) if y]
    ow = rpc('getMultipleAccounts', [[o for _, o, _ in owners], {"encoding": "base64", "commitment": "processed"}])['value']
    holder = None
    for (acct, o, amt), info in zip(owners, ow):
        if info and info['owner'] != '11111111111111111111111111111111' and info['data'][0] and curve is None and len(base64.b64decode(info['data'][0])) >= 49 and o not in (AGENT_USER,):
            d = base64.b64decode(info['data'][0])
            if info['owner'].startswith('6EF8'): curve = (o, d)
        elif info and info['owner'] == '11111111111111111111111111111111' and info['lamports'] > 3_000_000 and amt > 0 and holder is None and o not in (a.payer, AGENT_USER):
            # the engine sells from the wallet's ASSOCIATED token account (ours always is: the try creates it): take a holder that uses one
            if build('--ata', '--payer', o, '--mint', mint) == acct: holder = (o, amt, acct)
    assert curve, 'bonding curve not among the largest accounts'
    vtok, vsol, rtok, rsol = struct.unpack_from('<QQQQ', curve[1], 8)
    print('bonding curve %s: virtual SOL %.4f, virtual tokens %.0f, real SOL %.4f | price %.3e lamports/raw' % (curve[0], vsol / 1e9, vtok, rsol / 1e9, vsol / vtok))
    # the payer: a funded PUBLIC address without a token account of this mint (ours first; a simulation needs no signature)
    for cand in [a.payer, '8qtTJ6UPTw2gWwxrJtCjxFU8drkPRDeENZ6e9Af9QxXT', 'FMN9nz2fs1X9XEVLi58VtQoJfsX75pySEsmvDQaTu25X']:
        bal = (rpc('getBalance', [cand, {"commitment": "processed"}]) or {}).get('value', 0)
        has = (rpc('getTokenAccountsByOwner', [cand, {"mint": mint}, {"encoding": "base64", "commitment": "processed"}]) or {}).get('value') or []
        print('payer candidate %s: %.4f SOL, token accounts of this mint: %d' % (cand[:8], bal / 1e9, len(has)))
        if bal > 150_000_000 and not has: a.payer = cand; break
    slot = rpc('getSlot', [{"commitment": "processed"}])
    spend = 57_000_000; x = spend / 1.0125
    out_now = int(vtok * x / (vsol + x))
    res = {'mint': mint, 'payer': a.payer, 'slot': slot, 'vsol': vsol, 'vtok': vtok, 'rsol': rsol, 'cases': []}
    def case(name, b64, want):
        err, cu, logs = sim(b64)
        keep = [l for l in logs if ('6EF8' in l or 'L2TEx' in l or 'Instruction: BuyExact' in l or 'Instruction: Sell' in l or 'rror' in l or 'Left' in l or 'Right' in l) and 'invoke [2]' not in l]
        print('\n== %s\n   err: %s | CU %s | expected: %s' % (name, json.dumps(err), cu, want))
        for l in keep[-14:]: print('   ' + l[:170])
        res['cases'].append({'case': name, 'err': err, 'cu': cu, 'logs': logs, 'want': want})
    # The agent moves the price by tens of percent (sometimes several-fold) between a read and the simulation, so the curve is
    # re-read right before each buy case and the cases that must not depend on it use wide margins.
    def fresh():
        d = base64.b64decode(rpc('getAccountInfo', [curve[0], {"encoding": "base64", "commitment": "processed"}])['value']['data'][0])
        vt, vs = struct.unpack_from('<QQ', d, 8)
        return vt, vs, int(vt * x / (vs + x))
    # 1. a buy that should fill: the engine's try with min tokens out at HALF of what the curve gives now
    vt, vs, out_now = fresh()
    case('BUY that should fill (0.057 SOL, min-out 50%% of the quote now = %d, virtual SOL %.4f; deadline slot + 150) as %s' % (int(out_now * 0.5), vs / 1e9, a.payer[:8]),
         build('--payer', a.payer, '--mint', mint, '--spend', spend, '--min-out', int(out_now * 0.5), '--deadline', slot + 150), 'no error')
    # 2. the rule's own try with no dump: min-out for 0.70 x the price just read -> pump's slippage error 6042
    vt, vs, out_now = fresh()
    vl = vs * 0.7 ** 0.5; tl = vs * vt / vl
    case('BUY whose price limit fails: the rule\'s limit, min-out %d for 0.70 x the price just read (virtual SOL %.4f)' % (int(tl * x / (vl + x)), vs / 1e9),
         build('--payer', a.payer, '--mint', mint, '--spend', spend, '--min-out', int(tl * x / (vl + x)), '--deadline', slot + 150), 'Custom 6042 at the pump buy (BuySlippageBelowMinTokensOut) unless the price fell 30% in the second since the read')
    # 2a. the same with a min-out no move can reach (50 x the quote)
    case('BUY whose price limit fails for sure (min-out 50 x the quote = %d)' % (out_now * 50),
         build('--payer', a.payer, '--mint', mint, '--spend', spend, '--min-out', out_now * 50, '--deadline', slot + 150), 'Custom 6042 at the pump buy')
    # 2b. a deadline in the past -> the Lighthouse guard fails first
    case('BUY with a slot deadline in the past', build('--payer', a.payer, '--mint', mint, '--spend', spend, '--min-out', int(out_now * 0.5), '--deadline', slot - 50), 'the Lighthouse assertion fails (instruction 2)')
    vt, vs, out_now = fresh()
    # 3. OUR OWN round trip in one transaction: the try, then the engine's sell of the tokens the buy guaranteed (its min-out)
    rt = lambda min_sol: build('--roundtrip', '--payer', a.payer, '--mint', mint, '--spend', spend, '--min-out', int(out_now * 0.5), '--deadline', slot + 150, '--amount', int(out_now * 0.5), '--min-sol', min_sol, '--cu-limit', 250000)
    case('ROUND TRIP: the try, then the engine\'s sell_v3 of %d raw tokens (the buy\'s min-out), min SOL 0' % int(out_now * 0.5), rt(0), 'no error')
    case('ROUND TRIP with a sell min SOL it cannot reach (1,000 SOL)', rt(1000 * 10**9), 'pump\'s sell slippage error at instruction 6')
    # 4. a real holder's whole balance through the engine's sell_ix (the balance re-read just before)
    if holder:
        b = rpc('getTokenAccountBalance', [holder[2], {"commitment": "processed"}])
        amt = int(((b or {}).get('value') or {}).get('amount') or 0)
        print('holder %s token account %s balance now %d' % (holder[0][:8], holder[2][:8], amt))
        if amt:
            case('SELL of %d raw tokens (its whole balance) by holder %s (the engine\'s sell_v3, min SOL 0)' % (amt, holder[0][:8]),
                 build('--sell', '--payer', holder[0], '--mint', mint, '--amount', amt, '--min-sol', 0), 'no error')
    else: print('no ordinary holder with an associated token account among the largest accounts: holder sell not simulated')
    json.dump(res, open(os.path.join(HERE, 'mh1_sim_result.json'), 'w'), indent=1)
if __name__ == '__main__': main()
