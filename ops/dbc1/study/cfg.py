"""PoolConfig / VirtualPool account decoders (layout from state/config.rs, state/virtual_pool.rs @4d8f638; zero-copy, 8-byte disc)."""
import base64, struct
from rpc import rpc
from dbc import b58e


def u128(b, o):
    return int.from_bytes(b[o:o + 16], "little")


def dec_config(b):
    c = dict(quote_mint=b58e(b[8:40]), fee_claimer=b58e(b[40:72]), leftover_receiver=b58e(b[72:104]))
    c["cliff_fee_num"], c["second_factor"], c["third_factor"] = struct.unpack_from("<QQQ", b, 104)
    c["first_factor"], c["base_fee_mode"] = struct.unpack_from("<HB", b, 128)
    c["dyn_init"] = b[136]
    c["max_vol_acc"], c["var_fee_control"] = struct.unpack_from("<II", b, 144)
    c["bin_step"], c["filter_period"], c["decay_period"], c["dyn_reduction"] = struct.unpack_from("<HHHH", b, 152)
    c["transfer_fee_bps"] = struct.unpack_from("<H", b, 216)[0]
    names = ["collect_fee_mode", "migration_option", "activation_type", "token_decimal", "version", "token_type", "quote_token_flag",
             "partner_perm_locked_liq_pct", "partner_liq_pct", "creator_perm_locked_liq_pct", "creator_liq_pct", "migration_fee_option",
             "fixed_token_supply_flag", "creator_trading_fee_pct", "token_update_authority", "migration_fee_pct", "creator_migration_fee_pct"]
    for i, n in enumerate(names):
        c[n] = b[232 + i]
    c["swap_base_amount"], c["mig_quote_thr"], c["mig_base_thr"] = struct.unpack_from("<QQQ", b, 256)
    c["mig_sqrt_price"] = u128(b, 280)
    c["vest_amount_per_period"], c["vest_cliff_dur"], c["vest_freq"], c["vest_periods"], c["vest_cliff_unlock"] = struct.unpack_from("<QQQQQ", b, 296)
    c["pre_mig_supply"], c["post_mig_supply"] = struct.unpack_from("<QQ", b, 344)
    c["migrated_collect_fee_mode"], c["migrated_dynamic_fee"] = b[360], b[361]
    c["migrated_pool_fee_bps"] = struct.unpack_from("<H", b, 362)[0]
    c["migrated_base_fee_mode"], c["first_swap_min_fee"] = b[364], b[365]
    c["migrated_compounding_fee_bps"] = struct.unpack_from("<H", b, 366)[0]
    c["pool_creation_fee"] = struct.unpack_from("<Q", b, 368)[0]
    c["migrated_base_fee_bytes"] = b[376:392].hex()
    c["sqrt_start_price"] = u128(b, 392)
    curve = []
    for i in range(20):
        sp, liq = u128(b, 408 + 32 * i), u128(b, 424 + 32 * i)
        if sp == 0:
            break
        curve.append((sp, liq))
    c["curve"] = curve
    return c


def get_config(addr):
    r = rpc("getAccountInfo", [addr, {"encoding": "base64", "commitment": "finalized"}])
    if not r or not r.get("value"):
        return None
    b = base64.b64decode(r["value"]["data"][0])
    c = dec_config(b)
    c["len"] = len(b)
    c["addr"] = addr
    return c


def fee_at(c, elapsed):
    """Base fee fraction after `elapsed` activation points (slots if activation_type 0, seconds if 1)."""
    cliff, nper, freq, red, mode = c["cliff_fee_num"], c["first_factor"], c["second_factor"], c["third_factor"], c["base_fee_mode"]
    if mode == 2:
        return cliff / 1e9
    if freq == 0:
        return cliff / 1e9
    p = min(int(elapsed // freq), nper)
    if mode == 0:
        return (cliff - red * p) / 1e9
    return cliff * (1 - red / 10000) ** p / 1e9


def summary(c):
    Q = 2 ** 64
    p0 = (c["sqrt_start_price"] / Q) ** 2
    p1 = (c["mig_sqrt_price"] / Q) ** 2
    nper, freq = c["first_factor"], c["second_factor"]
    unit = "slot" if c["activation_type"] == 0 else "s"
    endfee = fee_at(c, nper * freq) if c["base_fee_mode"] != 2 else None
    return dict(addr=c["addr"], quote=c["quote_mint"][:4], claimer=c["fee_claimer"], thr=c["mig_quote_thr"], fee0=round(c["cliff_fee_num"] / 1e7, 3),
                fee_end=None if endfee is None else round(endfee * 100, 3), mode=c["base_fee_mode"], decay=f"{nper}x{freq}{unit}", dyn=c["dyn_init"],
                collect=c["collect_fee_mode"], mig_opt=c["migration_option"], ttype=c["token_type"], dec=c["token_decimal"],
                creator_fee_pct=c["creator_trading_fee_pct"], first_min=c["first_swap_min_fee"], segs=len(c["curve"]), px_mult=round(p1 / p0, 1) if p0 else None,
                mig_fee_bps=c["migrated_pool_fee_bps"], mig_fee_opt=c["migration_fee_option"], create_fee=c["pool_creation_fee"], tfee=c["transfer_fee_bps"],
                lp=(c["partner_perm_locked_liq_pct"], c["partner_liq_pct"], c["creator_perm_locked_liq_pct"], c["creator_liq_pct"]))
