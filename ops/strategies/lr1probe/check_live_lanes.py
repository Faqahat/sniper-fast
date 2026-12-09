#!/usr/bin/env python3
"""check_live_lanes.py [--cmd FILE.txt] [--routes STR] [--presend-routes STR] PROFILES.json [...]
The owner's lane rules (9 Dec 2026) on what a dip72 run would send: the live routes (--routes) and the pre-send routes
(--presend-live-routes) never name solami / bolt / bolt-ps; no send profile names bolt / bolt-ps; a profile naming solami is a reactive
"probe_only" profile (it serves LR1 probes only; the engine sends any other buy resolved to it on base). Exit 1 on any violation."""
import sys, re, json, argparse
ap = argparse.ArgumentParser()
ap.add_argument('profiles', nargs='*')
ap.add_argument('--cmd'); ap.add_argument('--routes'); ap.add_argument('--presend-routes')
a = ap.parse_args()
BANNED_ROUTE = {'solami', 'bolt', 'bolt-ps'}
BANNED_PROFILE = {'bolt', 'bolt-ps'}
bad = []
routes = {}
if a.cmd:
    t = open(a.cmd).read()
    for k, flag in (('routes', '--routes'), ('presend', '--presend-live-routes')):
        m = re.search(re.escape(flag) + r'\s+"([^"]*)"', t)
        if m: routes[k] = m.group(1)
if a.routes is not None: routes['routes'] = a.routes
if a.presend_routes is not None: routes['presend'] = a.presend_routes
for k, r in routes.items():
    names = set(x for x in re.split(r'[;=+,]', r) if x)
    for n in sorted(names & BANNED_ROUTE): bad.append('%s routes name %s' % (k, n))
    print('%s routes: %d lane names checked' % (k, len(names)))
for pf in a.profiles:
    d = json.load(open(pf))
    for name, p in d.get('profiles', {}).items():
        lanes = [l.get('lane') for l in p.get('lanes', [])]
        for n in lanes:
            if n in BANNED_PROFILE: bad.append('%s: profile %s names %s' % (pf, name, n))
        if 'solami' in lanes and not (p.get('use') == 'reactive' and p.get('probe_only') is True):
            bad.append('%s: profile %s names solami but is not a reactive probe_only profile' % (pf, name))
    print('%s: %d profiles checked' % (pf, len(d.get('profiles', {}))))
for b in bad: print('VIOLATION:', b)
print('PASS' if not bad else 'FAIL (%d)' % len(bad))
sys.exit(1 if bad else 0)
