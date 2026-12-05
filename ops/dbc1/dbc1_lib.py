"""Shared helpers of the dbc1 report and its tests: the study's reference code (unmodified copies in ./study), the recorder
tape reader, the study's class / universe / R5 decision in Python, PKT time formatting.

The study modules are imported from ./study (copies of /home/it/sniper-studies/sniper-meteora-dbc-1205/src: dbc.py, cfg.py,
curve.py, feemodel.py, replay.py). Nothing here goes on line."""
import base64, glob, gzip, json, os, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "study"))
import dbc                                  # noqa: E402  (the study's transaction decoder)
from cfg import dec_config                  # noqa: E402  (the study's PoolConfig decoder)

WSOL = dbc.WSOL
USDC = dbc.USDC
SOLUSD = 55.4                               # t04_census.py's fixed price (only moves the class of USDC-quoted configs)
PKT = 5 * 3600


def pkt(ts, fmt="%d %b %I:%M:%S %p"):
    """Unix seconds -> PKT (UTC+5), 12-hour clock"""
    return time.strftime(fmt, time.gmtime(ts + PKT))


def pkt_day(ts):
    return time.strftime("%d %b", time.gmtime(ts + PKT))


def cfg_class(c):
    """t04_census.py: A factory (threshold < 0.01 SOL), B self-filled farm (flat fee <= 1% and either threshold < 21 SOL or
    >= 50% of the migrated liquidity free to creator / partner), C real launch. Returns (class, fee0, fee_end, thr_sol)"""
    nper, freq, mode = c["first_factor"], c["second_factor"], c["base_fee_mode"]
    cliff = c["cliff_fee_num"] / 1e9
    if mode == 2 or freq == 0:
        fee_end = cliff
    elif mode == 0:
        fee_end = (c["cliff_fee_num"] - c["third_factor"] * nper) / 1e9
    else:
        fee_end = cliff * (1 - c["third_factor"] / 10000) ** nper
    q = 1e-9 if c["quote_mint"] == WSOL else (1e-6 / SOLUSD if c["quote_mint"] == USDC else None)
    thr = c["mig_quote_thr"] * q if q is not None else 1e9
    flat = cliff <= 0.0101 and cliff == fee_end
    free = (c["creator_liq_pct"] + c["partner_liq_pct"]) >= 50
    cls = "A" if thr < 0.01 else ("B" if flat and (thr < 21 or free) else "C")
    return cls, cliff, fee_end, thr


def decide(c, mint):
    """The study's universe (class C, SOL quote, flat fee <= 5% with no decay: t22_snipe_select.py) and fixed filter R5 (not a
    Bags token, SPL token, no dynamic fee, no transfer fee). Returns (class, [failing reasons])"""
    cls, fee0, fee_end, _ = cfg_class(c)
    why = []
    if cls != "C":
        why.append("class_" + cls)
    if c["quote_mint"] != WSOL:
        why.append("quote_not_sol")
    if fee0 != fee_end:
        why.append("fee_not_flat")
    if fee0 > 0.05:
        why.append("fee_above_max")
    if mint.endswith("BAGS"):
        why.append("mint_suffix")
    if c["token_type"] != 0:
        why.append("token2022")
    if c["dyn_init"] != 0:
        why.append("dynamic_fee")
    if c["transfer_fee_bps"] != 0:
        why.append("transfer_fee")
    return cls, why


def load_configs(*paths):
    """{"k": pubkey, "d": base64} lines (the bot's dbc1_configs.jsonl, a seed file, the test fixture) -> {pubkey: decoded dict}"""
    out = {}
    for p in paths:
        if not p or not os.path.exists(p):
            continue
        for l in open(p):
            l = l.strip()
            if not l.startswith("{"):
                continue
            try:
                j = json.loads(l)
                b = base64.b64decode(j["d"])
                if len(b) >= 1048:
                    out[j["k"]] = dec_config(b)
            except Exception:
                continue
    return out


def tape_files(tape, t_from=None, t_to=None):
    """Recorder files (txs_<unix bucket start>.jsonl.gz, 5-minute buckets of block time) of a directory or a list, in bucket order"""
    fs = []
    for d in (tape if isinstance(tape, (list, tuple)) else [tape]):
        fs += sorted(glob.glob(os.path.join(d, "txs_*.jsonl.gz"))) if os.path.isdir(d) else [d]
    def bucket(f):
        try:
            return int(os.path.basename(f).split("_")[1].split(".")[0])
        except Exception:
            return 0
    fs = [f for f in fs if (t_from is None or bucket(f) + 300 > t_from) and (t_to is None or bucket(f) < t_to)]
    return sorted(fs, key=lambda f: (bucket(f), f))


def read_tape(files):
    """Yield (slot, index, sig, tx json) of every recorded transaction once, sorted by (slot, index) within a bucket"""
    seen = set()
    i = 0
    base = lambda f: os.path.basename(f)
    while i < len(files):
        name, batch = base(files[i]), []
        while i < len(files) and base(files[i]) == name:
            with gzip.open(files[i], "rt") as fh:
                for line in fh:
                    try:
                        r = json.loads(line)
                    except Exception:
                        continue
                    t = r.get("tx")
                    if t is None or r["sig"] in seen:
                        continue
                    seen.add(r["sig"])
                    batch.append((t["slot"], t.get("transactionIndex") or 0, r["sig"], t))
            i += 1
        batch.sort(key=lambda x: (x[0], x[1]))
        for x in batch:
            yield x
