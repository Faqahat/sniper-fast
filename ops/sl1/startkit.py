#!/usr/bin/env python3
"""sl1 START KIT (dip101): both start files of the SELLER arm from the newest tape on this host, checked, "OK" or "NOT OK".

  startkit.py                 -> OUT/sl1_young.sl1m .sl1s, sl1_n89.sl1m .sl1n, SHA256SUMS, REPORT.txt; exit code 0 = OK, 2 = NOT OK
  startkit.py --closed-only   without the tape that is still being recorded (a test, or yesterday's end)
  startkit.py --upto SLOT     nothing after this slot (a test: the files as they would have been then)

How: the wallets' records at the end of the last finished tape are kept (BASE); every later finished tape is added once and becomes the new BASE; the
tape that is still growing is read from its start to its last closed chunk each time (never kept as a BASE). Reads the tapes, writes only below KIT.
It installs nothing, talks to no server, needs no key. Every program it starts runs in one 4 GB scope with low priority (startkit.sh).
The two readers (xf: trades, gx: everybody's tries) are the daily job's binaries, copied; their sha256 is checked."""
import argparse, fcntl, hashlib, json, os, shutil, subprocess, sys, time
import numpy as np

TAPES = '/data/tapes/collect/'
KIT = os.environ.get('SL1_KIT', '/home/it/sniper-data/dip101-seller/kit/')
HERE = os.path.dirname(os.path.abspath(__file__)) + '/'
BIN = os.environ.get('SL1_BIN', HERE + 'bin/')
SHA = {  # what this kit was tested with; the two models' are fixed in the engine too (src/seller_model.rs)
    'sl1_young.sl1m': 'dd5452629b4056a82c7f5a15ff6688f0c85871dc5741c9e366b3738027eb9982',
    'sl1_n89.sl1m': '30274a2e157008e1af7dd4784bf0769d12690e1283428a38d32fdfcf770702d4',
    'xf': '4776b772b760fbeda43a45e41a3790a8ca6f5fa053022427b6e2ddb2355b3374',
    'gx': '1622a1ca8da68654893bed56e99ecc6bb06be938a986a98860d02f5652d7ed2f',
}
READY = '/data/tapes/program-1224/dailyjob/store/'  # the daily job's extracts of finished tapes: used when they reach the tape's end
SLOT_S = 0.216
MAX_AGE_H = 24.0       # the engine's sl1_max_age_h
HOUR = 16667           # slots
# limits, from the tapes of 21 to 25 Dec (whole days and single hours; widened by 2): the arms per slot and hour, the growth of the tables per day
LIM = {'tries of others a slot': (15, 230), 'coin-slots a slot': (1.3, 7.5), 'YOUNG arms an hour': (120, 3000), 'N89 arms an hour': (60, 2100), 'both an hour': (14, 700)}
T = np.dtype([('s', '<u4'), ('i', '<u2'), ('j', 'u1'), ('flags', 'u1'), ('mint', '<u4'), ('user', '<u4'), ('signer', '<u4'), ('sol', '<u8'), ('tok', '<u8'), ('vsol', '<u8'), ('vtok', '<u8'), ('sdp', '<i8'), ('fee', '<u4'), ('tip', '<u4'), ('fbp', '<u2'), ('nev', '<u2')])
G = np.dtype([('s', '<u4'), ('mint', '<u4'), ('signer', '<u4'), ('prog', '<u4'), ('nn', '<u2'), ('nf', '<u2'), ('nb', '<u2'), ('i1', '<u2'), ('i3', '<u2'), ('il', '<u2'), ('cu', '<u4'), ('cul', '<u4'), ('code', '<u4'), ('fee', '<u4'), ('fl', 'u1'), ('nm', 'u1'), ('ntip', '<u2')])
GT = np.dtype([('s', '<u4'), ('n', '<u2'), ('kind', 'u1'), ('nm', 'u1'), ('mint', '<u8'), ('sig', '<u8')])
K = 30e9 * 1.073e15
AL = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'
T0 = time.time()
LOG, BAD, WARN = [], [], []


def pkt(t, f='%d %b %I:%M %p'):
    return time.strftime(f, time.gmtime(t + 18000)) + ' PKT'


def say(*a):
    x = ' '.join(str(q) for q in a)
    LOG.append(x)
    print(f'[{time.time() - T0:5.0f} s] {x}', flush=True)


def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 22), b''):
            h.update(b)
    return h.hexdigest()


def b58d(s):
    n = 0
    for c in s:
        n = n * 58 + AL.index(c)
    return n.to_bytes(32, 'big')


def status(run):
    try:
        return json.load(open(f'{TAPES}{run}/status.json'))
    except Exception:
        return {}


def closed(run):
    return str(status(run).get('phase', '')).startswith(('enrich-drain', 'final', 'DONE')) and status(run).get('end_slot')


def run_cmd(c, what):
    r = subprocess.run(c, capture_output=True, text=True)
    if r.returncode:
        sys.exit(finish(f'{what} failed: ' + (r.stderr.strip()[-300:] or r.stdout.strip()[-300:])))
    return r.stdout


def files_last(p):
    return max(int(x.split()[3]) for x in open(p + '.files.txt'))


def extract(run, live, threads):
    """a tape -> (trades prefix, tries file, seconds). live: its closed chunks only (all but the newest file)"""
    t = time.time()
    if not live:
        p, g = READY + 'tr/' + run, READY + f'gt/{run}.npy'
        try:
            if files_last(p) >= status(run)['end_slot'] - 100 and os.path.getsize(g) > 1000 and os.path.getmtime(g) >= os.path.getmtime(p + '.tr.bin'):
                say(f'{run}: the daily job has read it already')
                return p, g
        except Exception:
            pass
    d = KIT + 'work/' + run
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d + '/tape/txs')
    fs = sorted(x for x in os.listdir(f'{TAPES}{run}/txs') if x.endswith('.gz'))
    fs = fs[:-1] if live else fs
    if not fs:
        sys.exit(finish(f'{run}: no closed chunk yet'))
    for f in fs:
        os.symlink(f'{TAPES}{run}/txs/{f}', f'{d}/tape/txs/{f}')
    p = d + '/x'
    run_cmd([BIN + 'xf', d + '/tape', p], 'reading the trades')
    if os.path.exists(p + '.fa.bin'):
        os.remove(p + '.fa.bin')
    t1 = time.time()
    # coins that stay on the standard curve, no Mayhem coins (the study's list for the tries)
    a = np.fromfile(p + '.tr.bin', dtype=T)
    m = a['mint']
    off = np.abs(a['vsol'].astype(float) * a['vtok'].astype(float) / K - 1) > 1e-6
    b = np.zeros(int(m.max()) + 1, bool)
    b[m[off]] = True
    ids = np.unique(m)
    st = ids[~b[ids]]
    kb = np.fromfile(p + '.keys.bin', dtype=np.uint8).reshape(-1, 32)
    kid = {kb[k].tobytes(): k for k in st.tolist()}
    may = set()
    for l in open(f'{TAPES}{run}/launches.jsonl', errors='replace'):
        if 'InitializeMayhemState' in l:
            try:
                k = kid.get(b58d(json.loads(l)['mint']))
            except Exception:
                continue
            if k is not None:
                may.add(k)
    del a
    np.array([x for x in st.tolist() if x not in may], dtype='<u4').tofile(d + '/mints')
    out = run_cmd([BIN + 'gx', d + '/tape', p, d + '/mints', d + '/g', str(threads)], 'reading the tries')
    if ' badf 0 ' not in out:
        BAD.append('a chunk file could not be read to its end: ' + out.strip()[-160:])
    g = np.fromfile(d + '/g.gt.bin', dtype=G)
    kb = np.r_[kb, np.fromfile(d + '/g.newkeys.bin', dtype=np.uint8).reshape(-1, 32)]
    h = np.ascontiguousarray(kb[:, :8]).view('<u8').ravel()
    g = g[np.argsort(g['s'], kind='stable')]
    z = np.zeros(len(g), GT)
    z['s'] = g['s']
    z['n'] = np.minimum(g['nn'].astype(int) + g['nf'] + g['nb'], 65535)
    z['kind'] = (g['nn'] > 0) + 2 * (g['nf'] > 0) + 4 * (g['nb'] > 0)
    z['nm'] = g['nm']
    z['mint'] = h[g['mint']]
    z['sig'] = h[g['signer']]
    np.save(d + '/tries.npy', z)
    for x in ('mints', 'g.gt.bin', 'g.newkeys.bin'):
        os.remove(d + '/' + x)
    say(f'{run}: {len(fs)} chunks read, trades {t1 - t:.0f} s, tries {time.time() - t1:.0f} s ({int(z["n"].sum()):,} tries)')
    return p, d + '/tries.npy'


def holes(p, lo, hi):
    """(share of slots with a block %, longest hole in slots) of an extract between two slots"""
    s = np.fromfile(p + '.sl.bin', dtype='<u4').reshape(-1, 3)[:, 0]
    s = np.unique(s[(s >= lo) & (s <= hi)])
    if len(s) < 2:
        return 0.0, hi - lo
    return 100.0 * len(s) / (s[-1] - s[0] + 1), int(np.diff(s).max()) - 1


def grab(txt, a):
    try:
        return float(txt.split(a, 1)[1].split()[0].strip('+,'))
    except Exception:
        return float('nan')


def step(run, p, g, base, out, stop, picks):
    """one tape on top of the records `base` -> `out`.sl1s / .sl1n and the numbers of its arms"""
    c = [BIN + 'sl1_replay', 'both', '-', '-', '--tr', p, '--gt', g, '--launches', f'{TAPES}{run}/launches.jsonl', '--model-y', BIN + '../models/sl1_young.sl1m', '--model-n', BIN + '../models/sl1_n89.sl1m',
         '--in-y', base + '.sl1s', '--in-n', base + '.sl1n', '--size', '0.25', '--picks', picks, '--out', out] + (['--stop', str(stop)] if stop else [])
    t = time.time()
    x = run_cmd(c, f'the records of {run}')
    n = grab(x, 'tape slots ')
    r = {'slots': n, 'tries of others a slot': grab(x.split(' N89 Cnt', 1)[1], ' tries: ') / n, 'coin-slots a slot': grab(x, 'coin-slots scored ') / n, 'YOUNG arms an hour': grab(x, 'YOUNG arms ') / n * HOUR, 'N89 arms an hour': grab(x, 'N89 arms ') / n * HOUR, 'both an hour': grab(x, ' both ') / n * HOUR}
    l = [q for q in x.splitlines() if q.startswith('start files')][0]
    r['slot'] = int(l.split('up to slot ')[1].split(',')[0])
    r['wallets'] = [int(q) for q in l.split(', ')[1].split(' wallets')[0].split(' / ')]
    say(f'{run}: records in {time.time() - t:.0f} s | {n:,.0f} slots | ' + ' | '.join(f'{k} {v:,.1f}' for k, v in r.items() if k in LIM) + f' | wallets {r["wallets"][0]:,} / {r["wallets"][1]:,}')
    return r


def finish(err=None):
    """the verdict, to the screen and to REPORT.txt; -> exit code"""
    if err:
        BAD.append(err)
    v = 'NOT OK: ' + '; '.join(BAD) if BAD else 'OK'
    for w in WARN:
        say('  note: ' + w)
    say(('=' * 12) + ' SL1 START KIT ' + v)
    os.makedirs(KIT + 'out', exist_ok=True)
    open(KIT + 'out/REPORT.txt', 'w').write('\n'.join(LOG) + '\n')
    if BAD:  # nothing that could be copied by mistake
        for f in ('sl1_young.sl1s', 'sl1_n89.sl1n', 'SHA256SUMS'):
            if os.path.exists(KIT + 'out/' + f):
                os.replace(KIT + 'out/' + f, KIT + 'out/NOT_OK_' + f)
    return 2 if BAD else 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--closed-only', action='store_true')
    ap.add_argument('--upto', type=int, default=0)
    ap.add_argument('--threads', type=int, default=3)
    o = ap.parse_args()
    os.makedirs(KIT + 'state', exist_ok=True)
    os.makedirs(KIT + 'out', exist_ok=True)
    os.makedirs(KIT + 'work', exist_ok=True)
    lk = open(KIT + 'lock', 'w')
    try:
        fcntl.flock(lk, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        print('NOT OK: another start kit is running')
        return 2
    for f in ('sl1_young.sl1s', 'sl1_n89.sl1n', 'SHA256SUMS', 'REPORT.txt'):  # an older kit never looks like today's
        for q in (f, 'NOT_OK_' + f):
            if os.path.exists(KIT + 'out/' + q):
                os.remove(KIT + 'out/' + q)
    say('start kit of the SELLER arm, ' + pkt(time.time()))
    for f, want in SHA.items():
        p = BIN + ('../models/' + f if f.endswith('.sl1m') else f)
        if not os.path.exists(p) or sha(p) != want:
            return finish(f'{p} is not the file this kit was tested with')
    bases = sorted(x[:-5] for x in os.listdir(KIT + 'state') if x.endswith('.json') and x.startswith('run_'))
    if not bases:
        return finish('no BASE state in ' + KIT + 'state')
    if o.upto:
        bases = [b for b in bases if json.load(open(f'{KIT}state/{b}.json'))['slot'] < o.upto]
    base = None
    for b in reversed(bases):  # the newest one that is whole; an older one costs a tape more to read and gives the same records
        try:
            bj = json.load(open(f'{KIT}state/{b}.json'))
            why = next((f'{b}.{e} is missing' if not os.path.exists(f'{KIT}state/{b}.{e}') else f'{b}.{e} is not as it was written ({os.path.getsize(f"{KIT}state/{b}.{e}"):,} bytes, another sha256)'
                        for e in ('sl1s', 'sl1n') if not os.path.exists(f'{KIT}state/{b}.{e}') or sha(f'{KIT}state/{b}.{e}') != bj[e]), None)
        except (OSError, ValueError, KeyError) as x:
            why = f'{b}.json cannot be read ({x})'
        if why is None:
            base = b
            break
        WARN.append(f'BASE state {why}: going back to an older one')
        say('!!! ' + WARN[-1])
    if base is None:
        return finish('no BASE state that is whole in ' + KIT + 'state')
    say(f'BASE: end of {base}, slot {bj["slot"]}, wallets {bj["wallets"][0]:,} / {bj["wallets"][1]:,}')
    tapes = sorted(x for x in os.listdir(TAPES) if x.startswith('run_') and x > base and os.path.isdir(f'{TAPES}{x}/txs'))
    cur, last, used = f'{KIT}state/{base}', dict(bj), []
    fin = {'run': base, 'wallets': bj['wallets']}  # the last finished tape: what "yesterday's" means below
    for i, run in enumerate(tapes):
        nxt = status(tapes[i + 1]).get('start_slot') if i + 1 < len(tapes) else None
        live = not (closed(run) and nxt)
        if live and (o.closed_only or i + 1 < len(tapes)):
            if i + 1 < len(tapes):
                WARN.append(f'{run} is not finished although a newer tape runs: left out')
            continue
        if status(run).get('start_slot') and last['slot'] >= (o.upto or 1 << 40):
            break
        p, g = extract(run, live, o.threads)
        stop = o.upto or (nxt - 1 if nxt else 0)
        out = f'{KIT}work/live' if live or o.upto else f'{KIT}state/{run}'
        r = step(run, p, g, cur, out, stop, f'{KIT}work/picks_{run}.tsv')
        sh, ho = holes(p, last['slot'] + 1, r['slot'])
        gap = (status(run).get('start_slot') or 0) - last['slot'] - 1
        say(f'{run}: {sh:.2f} % of its slots have a block, longest hole {ho} slots; {max(gap, 0):,} slots between it and the records before')
        if sh < 97 or ho > 300:
            BAD.append(f'{run}: {sh:.1f} % of the slots have a block, longest hole {ho} (limits 97 %, 300)')
        if gap > 2 * HOUR:
            WARN.append(f'{gap / HOUR:.1f} h without a tape before {run}')
        for k, (a, b) in LIM.items():
            if r['slots'] >= HOUR / 2 and not a <= r[k] <= b:
                BAD.append(f'{run}: {k} {r[k]:,.1f}, outside {a} .. {b}')
        days = r['slots'] / (24 * HOUR)
        for j, w in enumerate(('YOUNG', 'N89')):
            up = r['wallets'][j] / last['wallets'][j] - 1
            if not 0 <= up <= 0.02 + 0.12 * days:
                BAD.append(f'{run}: the {w} table went from {last["wallets"][j]:,} to {r["wallets"][j]:,} wallets ({100 * up:+.1f} %)')
        if not live and not o.upto and not BAD:
            j = {'slot': r['slot'], 'wallets': r['wallets'], 'made': pkt(time.time()), 'sl1s': sha(out + '.sl1s'), 'sl1n': sha(out + '.sl1n'), 'arms': {k: r[k] for k in LIM}}
            json.dump(j, open(out + '.json.tmp', 'w'))
            os.replace(out + '.json.tmp', out + '.json')
            fin = {'run': run, 'wallets': r['wallets']}
        cur, last = out, r
        used.append(run)
        if p.startswith(KIT):  # the picture of a tape is big (0.6 GB a day)
            shutil.rmtree(KIT + 'work/' + run, ignore_errors=True)
        if BAD:
            return finish()
        if o.upto and r['slot'] >= o.upto - 2:
            break
    if not used:
        WARN.append('no newer tape: these are the BASE files')
    # ---- the four files as the server wants them, read back by the engine's own reader
    F = {'sl1_young.sl1m': BIN + '../models/sl1_young.sl1m', 'sl1_n89.sl1m': BIN + '../models/sl1_n89.sl1m', 'sl1_young.sl1s': cur + '.sl1s', 'sl1_n89.sl1n': cur + '.sl1n'}
    for f, p in F.items():
        shutil.copyfile(p, KIT + 'out/' + f + '.tmp')
        os.replace(KIT + 'out/' + f + '.tmp', KIT + 'out/' + f)
    x = run_cmd([BIN + 'sl1_replay', 'files'] + [KIT + 'out/' + f for f in ('sl1_young.sl1m', 'sl1_young.sl1s', 'sl1_n89.sl1m', 'sl1_n89.sl1n')], 'reading the files back')
    say('read back by the engine\'s own reader: ' + x.strip().replace('\n', ' | '))
    if f'slot {last["slot"]},' not in x or x.count(f'slot {last["slot"]},') != 2 or f'{last["wallets"][0]} wallets' not in x or f'{last["wallets"][1]} wallets' not in x:
        BAD.append('the files read back do not hold what was written')
    # ---- age against the chain
    s = [status(t) for t in sorted(x for x in os.listdir(TAPES) if x.startswith('run_'))[-2:]]
    s = max(s, key=lambda q: q.get('last_slot') or 0)
    now = (s.get('last_slot') or 0) + (time.time() - (s.get('last_block_time') or 0)) / SLOT_S
    age = (now - last['slot']) * SLOT_S / 3600
    dead = time.time() + (MAX_AGE_H - age) * 3600
    say(f'up to slot {last["slot"]}, {age:.1f} h old now; the engine takes it until {pkt(dead)} (sl1_max_age_h {MAX_AGE_H:.0f})')
    say(f'wallets YOUNG {last["wallets"][0]:,} ({last["wallets"][0] - fin["wallets"][0]:+,} against the end of {fin["run"]}), N89 {last["wallets"][1]:,} ({last["wallets"][1] - fin["wallets"][1]:+,})')
    if not o.upto and age > 3:
        (WARN if age < 20 else BAD).append(f'the newest records are {age:.1f} h old' + (' (a fresh kit is about 0.3 h)' if age < 20 else ': the engine refuses them at 24 h'))
    sums = []
    for f in F:
        sums.append(f'{sha(KIT + "out/" + f)}  {f}')
        say(f'  {sums[-1]}  {os.path.getsize(KIT + "out/" + f):,} bytes  -> /root/dip/{f}')
    open(KIT + 'out/SHA256SUMS', 'w').write('\n'.join(sums) + '\n')
    say('control file: "sl1": "log"   (nothing else: the four paths above are the defaults)')
    return finish()


if __name__ == '__main__':
    if os.environ.get('NOLOCK'):
        WARN.append('NOLOCK was used: this kit ran without a shared heavy lock, beside whatever else was running')
        say('!!! ' + WARN[-1])
    try:
        rc = main()
    except Exception as x:
        rc = finish(f'{type(x).__name__}: {x}')
    sys.exit(rc)
