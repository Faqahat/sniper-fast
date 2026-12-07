"""fixtures.py: real tape cases (study extraction r1206 / r1205tail, read through the study's own lib3.load) for mh3::decide_o's unit
tests: one passing O35 trigger and one per failing gate, the agent seller, our wallet. Prints Rust tuples. Read-only on the study."""
import sys, json
sys.path.insert(0, '/home/it/sniper-studies/sniper-mh3-1207/src')
import numpy as np
from lib3 import load, rr, AGENT, OURS
out = []
for tag in sys.argv[1:]:
    L = load(tag, txcols=('s', 'i', 'bt', 'p', 's2'))
    D = L['D']; wk = L['wk']; mk = L['mk']
    ours = L['widx'].get(OURS, -2)
    sell = D['b'] == 0
    drop1 = 1 - D['p'] / np.maximum(D['p0'], 1e-30)
    age = D['s'] - D['s_first']; v1 = D['vs']; rtv = rr(D['vt'])
    first = D['newm']
    ok = sell & ~first & (D['rec_gap'] >= 0)
    O = ok & ~D['ag'] & (D['u'] != ours)
    gate = (v1 >= 0.25e9) & (v1 < 2.4e9) & (rtv >= 0.30) & (age >= 60) & (D['nag'] >= 10)
    sel = {
        'pass': O & (drop1 >= 0.35) & gate & (drop1 < 0.6),
        'drop': O & (drop1 >= 0.30) & (drop1 < 0.35) & gate,
        'band_lo': O & (drop1 >= 0.35) & (v1 < 0.25e9) & (v1 > 0.1e9) & (rtv >= 0.3) & (age >= 60) & (D['nag'] >= 10),
        'band_hi': O & (drop1 >= 0.35) & (v1 >= 2.4e9) & (rtv >= 0.3) & (age >= 60) & (D['nag'] >= 10),
        'reserve': O & (drop1 >= 0.35) & (v1 >= 0.25e9) & (v1 < 2.4e9) & (rtv < 0.30) & (rtv > 0) & (age >= 60) & (D['nag'] >= 10),
        'young': O & (drop1 >= 0.35) & (v1 >= 0.25e9) & (v1 < 2.4e9) & (rtv >= 0.3) & (age < 60) & (D['nag'] >= 10),
        'few_agent_trades': O & (drop1 >= 0.35) & (v1 >= 0.25e9) & (v1 < 2.4e9) & (rtv >= 0.3) & (age >= 60) & (D['nag'] < 10),
        'agent_seller': ok & D['ag'] & (drop1 >= 0.35) & gate,
        'our_wallet': ok & (D['u'] == ours),
    }
    for name, m in sel.items():
        idx = np.flatnonzero(m)
        if len(idx) == 0: continue
        k = int(idx[len(idx) // 2])
        out.append(dict(name=name, tag=tag, mint=mk[D['m'][k]], seller=wk[D['u'][k]], slot=int(D['s'][k]), idx=int(D['i'][k]), first_slot=int(D['s_first'][k]), agn=int(D['nag'][k]),
                        v0=float(D['vs0'][k]), k0=float(D['vt0'][k]), sol=int(D['sol'][k]), tok=int(D['tok'][k]), vsol=int(D['vs'][k]), vtok=int(D['vt'][k]), rsol=int(D['rs'][k]),
                        drop1=float(drop1[k]), rtv=float(rtv[k]), n=int(len(idx))))
print(json.dumps(out, indent=0))
