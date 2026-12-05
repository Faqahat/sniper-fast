"""Fee model: base fee from the config's scheduler at a given elapsed time; helpers to attach it to trades.
VERIFIED against recorder events by src/t05_fee_check.py (out/fee_check.txt)."""
import json, os
import numpy as np
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
_C = None


def configs():
    global _C
    if _C is None:
        _C = json.load(open(f"{ROOT}/data/configs_all.json"))
    return _C


def base_fee(c, elapsed_points):
    """c = decoded config dict; elapsed in activation points (slots if activation_type==0 else seconds)."""
    cliff, nper, freq, red, mode = c["cliff_fee_num"], c["first_factor"], c["second_factor"], c["third_factor"], c["base_fee_mode"]
    if mode == 2 or freq == 0:
        return cliff / 1e9
    p = int(min(max(elapsed_points, 0) // freq, nper))
    if mode == 0:
        return (cliff - red * p) / 1e9
    return cliff * (1 - red / 10000) ** p / 1e9


def base_fee_vec(c, elapsed):
    cliff, nper, freq, red, mode = c["cliff_fee_num"], c["first_factor"], c["second_factor"], c["third_factor"], c["base_fee_mode"]
    e = np.asarray(elapsed, dtype="float64")
    if mode == 2 or freq == 0:
        return np.full(e.shape, cliff / 1e9)
    p = np.minimum(np.floor(np.maximum(e, 0) / freq), nper)
    if mode == 0:
        return (cliff - red * p) / 1e9
    return cliff * (1 - red / 10000) ** p / 1e9
