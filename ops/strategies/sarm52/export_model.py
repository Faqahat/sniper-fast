#!/usr/bin/env python3
"""dip52-sarm: export the FROZEN presend10 model 'A2_s2' (sklearn HistGradientBoostingRegressor) to a language-neutral binary.
Checks the pickle's sha256 against presend10/FROZEN.json first and refuses on a mismatch. Regenerates byte-identical output.

usage: export_model.py [out_dir = <repo>/data/sarm52]
writes  sarm_a2s2.bin        the trees (little-endian, layout below)
        sarm_a2s2.meta.json  feature names (model input order), counts, source + export sha256, threshold meaning

sarm_a2s2.bin layout (all little-endian):
  8 bytes  magic "SARMHGB1"
  u32 n_features (40)   u32 n_trees (250)   u32 n_nodes_total   f64 baseline
  per tree: u32 n_nodes, then n_nodes x 28-byte node:
     f64 value            node value as sklearn has it (a leaf's value already includes the learning rate)
     f64 num_threshold    go LEFT when x <= num_threshold (x = the float32 input widened to float64)
     u32 left   u32 right child indices inside this tree
     u16 feature_idx      model input index (order = meta "features")
     u8  missing_go_to_left   where a NaN input goes
     u8  is_leaf
score = baseline + sum over trees of the reached leaf's value   (mSOL per fill at 0.8 SOL: the training target was
p_ms12_s2 x 1000 clipped to [-400, 300]); the frozen arm threshold "th30" is score >= 30.0 (theta in FROZEN.json)."""
import sys, os, json, hashlib, struct
import numpy as np, pandas as pd
FROZEN = '/home/it/sniper-studies/presend10/FROZEN.json'; PKL = '/home/it/sniper-studies/presend10/data/final_models.pkl'
def sha(p): return hashlib.sha256(open(p, 'rb').read()).hexdigest()
fz = json.load(open(FROZEN)); got = sha(PKL)
if got != fz['data_sha256']['final_models']:
    print('final_models.pkl sha256 MISMATCH vs FROZEN.json - refusing', got); sys.exit(2)
out_dir = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', '..', 'data', 'sarm52')
os.makedirs(out_dir, exist_ok=True)
FM = pd.read_pickle(PKL); name = fz['primary']['model']; m = FM['models'][name]; G4 = list(FM['G4'])
assert name == 'A2_s2' and type(m).__name__ == 'HistGradientBoostingRegressor' and G4 == fz['primary']['features'] and m.n_features_in_ == len(G4) == 40
assert m._preprocessor is None and all(len(p) == 1 for p in m._predictors)
base = float(np.asarray(m._baseline_prediction).ravel()[0])
trees = [p[0].nodes for p in m._predictors]
assert not any(t['is_categorical'].any() for t in trees)
buf = bytearray(b'SARMHGB1'); buf += struct.pack('<IIId', len(G4), len(trees), sum(len(t) for t in trees), base)
for t in trees:
    buf += struct.pack('<I', len(t))
    for nd in t:
        leaf = int(nd['is_leaf'])
        buf += struct.pack('<ddIIHBB', float(nd['value']), float(nd['num_threshold']) if not leaf else 0.0, int(nd['left']), int(nd['right']), int(nd['feature_idx']) if not leaf else 0, int(nd['missing_go_to_left']), leaf)
binp = os.path.join(out_dir, 'sarm_a2s2.bin'); open(binp, 'wb').write(buf)
meta = dict(model=name, library='scikit-learn HistGradientBoostingRegressor', sklearn_version=__import__('sklearn').__version__, params=dict(max_depth=5, learning_rate=0.06, max_iter=250, min_samples_leaf=200, l2_regularization=10, loss='squared_error', random_state=0),
            n_trees=len(trees), n_nodes=int(sum(len(t) for t in trees)), n_leaves=int(sum(int(t['is_leaf'].sum()) for t in trees)), max_depth_seen=int(max(int(t['depth'].max()) for t in trees)), n_features=len(G4), features=G4, baseline=base,
            output='predicted mSOL per fill at 0.8 SOL (target p_ms12_s2 x 1000, clipped [-400, 300]): paper net of a buy landing 12 ms after the dump, 2-slot timer exit + 70 ms',
            threshold=dict(th30=float(fz['primary']['theta']), rule='arm when score >= theta AND top holder >= 3% AND a >= 3% dump within the last 20 slots'),
            n_train=fz['n_train'][name], source_sha256=dict(final_models_pkl=got, FROZEN_json=sha(FROZEN)), export_sha256=hashlib.sha256(bytes(buf)).hexdigest(), export_bytes=len(buf),
            input_note='inputs are float32 values (NaN = missing) widened to float64; split: NaN -> missing_go_to_left, else x <= num_threshold -> left')
json.dump(meta, open(os.path.join(out_dir, 'sarm_a2s2.meta.json'), 'w'), indent=1)
# self-check: a pure-numpy walk of the exported bytes against sklearn on random + NaN inputs
rng = np.random.default_rng(1); Xt = (rng.normal(0, 30, size=(4000, 40))).astype(np.float32); Xt[rng.random(Xt.shape) < 0.15] = np.nan
def walk(x):
    sc = base
    for t in trees:
        k = 0
        while not t[k]['is_leaf']:
            v = float(x[t[k]['feature_idx']])
            k = (t[k]['left'] if t[k]['missing_go_to_left'] else t[k]['right']) if v != v else (t[k]['left'] if v <= t[k]['num_threshold'] else t[k]['right'])
        sc += t[k]['value']
    return sc
ref = m.predict(Xt[:300]); mine = np.array([walk(x) for x in Xt[:300]])
print('export', binp, 'bytes', len(buf), 'sha256', meta['export_sha256']); print('trees', len(trees), 'nodes', meta['n_nodes'], 'leaves', meta['n_leaves'], 'baseline', base, 'self-check max |diff|', float(np.abs(ref - mine).max()))
