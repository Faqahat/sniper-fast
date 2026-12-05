"""DBC transaction decoder (from the public program source, repo MeteoraAg/dynamic-bonding-curve @4d8f638).
parse_tx(tx_json) -> dict with tx-level fields + list of DBC instructions + decoded events."""
import hashlib, json, os, struct

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DBC = "dbcij3LWUppWqq96dh6gJWwBifmcGfLSB5D4DuSMaqN"
DAMM2 = "cpamdpZCGKUy5JxQXB4dcpGPiikHawvSWAd6mEn1sGG"
DAMM1 = "Eo7WjKq67rjJQSZxS6z3YkapzY3eMj6Xy8X5EQVn5UaB"
WSOL = "So11111111111111111111111111111111111111112"
USDC = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
SYS = "11111111111111111111111111111111"
CB = "ComputeBudget111111111111111111111111111111"
TIPMAP = json.load(open(os.path.join(ROOT, "data", "tipmap.json")))

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
B58I = {c: i for i, c in enumerate(B58)}


def b58d(s):
    n = 0
    for c in s:
        n = n * 58 + B58I[c]
    raw = n.to_bytes((n.bit_length() + 7) // 8, "big") if n else b""
    pad = len(s) - len(s.lstrip("1"))
    return b"\0" * pad + raw


def b58e(b):
    n = int.from_bytes(b, "big")
    out = ""
    while n:
        n, r = divmod(n, 58)
        out = B58[r] + out
    pad = len(b) - len(b.lstrip(b"\0"))
    return "1" * pad + out


def disc(kind, name):
    return hashlib.sha256(f"{kind}:{name}".encode()).digest()[:8]


IX_NAMES = ["swap", "swap2", "swap2_with_transfer_hook", "initialize_virtual_pool_with_spl_token",
            "initialize_virtual_pool_with_token2022", "initialize_virtual_pool_with_token2022_transfer_hook",
            "create_config", "create_config2", "create_config_with_transfer_hook", "create_config2_with_transfer_hook",
            "claim_trading_fee", "claim_trading_fee2", "claim_creator_trading_fee", "claim_creator_trading_fee2",
            "claim_protocol_fee2", "claim_protocol_fee", "zap_protocol_fee", "migration_damm_v2", "migrate_meteora_damm",
            "migration_damm_v2_create_metadata", "migration_meteora_damm_create_metadata", "create_locker",
            "partner_withdraw_surplus", "creator_withdraw_surplus", "protocol_withdraw_surplus", "withdraw_leftover",
            "withdraw_migration_fee", "transfer_pool_creator", "create_virtual_pool_metadata", "create_partner_metadata",
            "claim_partner_pool_creation_fee", "claim_protocol_pool_creation_fee", "migrate_meteora_damm_lock_lp_token",
            "migrate_meteora_damm_claim_lp_token", "create_operator_account", "close_operator_account",
            "claim_legacy_pool_creation_fee", "revoke_transfer_hook", "create_token_badge", "close_token_badge"]
IX = {disc("global", n): n for n in IX_NAMES}
EV_NAMES = ["EvtSwap", "EvtSwap2", "EvtSwap3", "EvtSwap2WithTransferHook", "EvtSwap3WithTransferHook", "EvtInitializePool",
            "EvtInitializePoolWithTransferHook", "EvtCurveComplete", "EvtCurveCompleteWithTransferHook", "EvtClaimTradingFee",
            "EvtClaimCreatorTradingFee", "EvtClaimProtocolFee2", "EvtPartnerWithdrawSurplus", "EvtCreatorWithdrawSurplus",
            "EvtWithdrawLeftover", "EvtWithdrawMigrationFee", "EvtCreateConfigV2", "EvtCreateConfig3", "EvtUpdatePoolCreator",
            "EvtClaimPoolCreationFee", "EvtPartnerClaimPoolCreationFee", "EvtVirtualPoolMetadata", "EvtPartnerMetadata"]
EV = {disc("event", n): n for n in EV_NAMES}
EVENT_CPI_TAG = bytes.fromhex("e445a52e51cb9a1d")


def dec_event(data):
    """data = inner-ix data of the self-CPI (tag + event disc + borsh)."""
    if len(data) < 16 or data[:8] != EVENT_CPI_TAG:
        return None
    name = EV.get(data[8:16])
    if not name:
        return {"ev": "unknown", "d": data[8:16].hex()}
    b = data[16:]
    try:
        if name in ("EvtSwap2", "EvtSwap2WithTransferHook"):
            pool, config = b58e(b[0:32]), b58e(b[32:64])
            td, ref = b[64], b[65]
            a0, a1, mode = struct.unpack_from("<QQB", b, 66)
            o = 83
            inc_in, exc_in, left, out = struct.unpack_from("<QQQQ", b, o); o += 32
            sp = int.from_bytes(b[o:o + 16], "little"); o += 16
            tfee, pfee, rfee, qres, thr, ts = struct.unpack_from("<QQQQQQ", b, o)
            return dict(ev="swap2", pool=pool, config=config, dir=td, ref=ref, a0=a0, a1=a1, mode=mode, in_incl=inc_in,
                        in_excl=exc_in, left=left, out=out, sqrt_price=sp, trading_fee=tfee, protocol_fee=pfee,
                        referral_fee=rfee, quote_reserve=qres, mig_thr=thr, ts=ts)
        if name in ("EvtSwap3", "EvtSwap3WithTransferHook"):
            pool, config = b58e(b[0:32]), b58e(b[32:64])
            td, mode, ref, fob = b[64], b[65], b[66], b[67]
            return dict(ev="swap3", pool=pool, config=config, dir=td, mode=mode, ref=ref, fee_on_base=fob)
        if name == "EvtSwap":
            return dict(ev="swap1", pool=b58e(b[0:32]))
        if name in ("EvtInitializePool", "EvtInitializePoolWithTransferHook"):
            return dict(ev="init", pool=b58e(b[0:32]), config=b58e(b[32:64]), creator=b58e(b[64:96]), base_mint=b58e(b[96:128]),
                        pool_type=b[128], activation_point=struct.unpack_from("<Q", b, 129)[0], hook=name.endswith("Hook"))
        if name in ("EvtCurveComplete", "EvtCurveCompleteWithTransferHook"):
            br, qr = struct.unpack_from("<QQ", b, 64)
            return dict(ev="complete", pool=b58e(b[0:32]), config=b58e(b[32:64]), base_reserve=br, quote_reserve=qr)
        if name in ("EvtClaimTradingFee", "EvtClaimCreatorTradingFee"):
            ba, qa = struct.unpack_from("<QQ", b, 32)
            return dict(ev="claim_partner" if name == "EvtClaimTradingFee" else "claim_creator", pool=b58e(b[0:32]), base=ba, quote=qa)
        if name in ("EvtPartnerWithdrawSurplus", "EvtCreatorWithdrawSurplus"):
            return dict(ev=name, pool=b58e(b[0:32]), amount=struct.unpack_from("<Q", b, 32)[0])
        return dict(ev=name, pool=b58e(b[0:32]) if len(b) >= 32 else None)
    except Exception as e:
        return {"ev": name, "decode_err": str(e)}


def parse_tx(t):
    msg = t["transaction"]["message"]
    meta = t["meta"] or {}
    la = meta.get("loadedAddresses") or {}
    keys = msg["accountKeys"] + la.get("writable", []) + la.get("readonly", [])
    out = dict(sig=t["transaction"]["signatures"][0], slot=t.get("slot"), bt=t.get("blockTime"), payer=keys[0],
               nsig=len(t["transaction"]["signatures"]), err=meta.get("err"), fee=meta.get("fee"),
               cu=meta.get("computeUnitsConsumed"), version=t.get("version"), nkeys=len(keys), n_static=len(msg["accountKeys"]),
               alts=[a["accountKey"] for a in (msg.get("addressTableLookups") or [])], idx=t.get("transactionIndex"))
    hdr = msg.get("header") or {}
    out["signers"] = msg["accountKeys"][:hdr.get("numRequiredSignatures", 1)]
    cul = cup = None
    tips = []
    top = []
    dbc_ix = []
    progs = []

    def handle(pid, accs, data, depth, outer_i):
        nonlocal cul, cup
        if pid == CB and data:
            if data[0] == 2:
                cul = int.from_bytes(data[1:5], "little")
            elif data[0] == 3:
                cup = int.from_bytes(data[1:9], "little")
        elif pid == SYS and len(data) >= 12 and int.from_bytes(data[:4], "little") == 2 and len(accs) >= 2:
            to = accs[1]
            if to in TIPMAP:
                tips.append([TIPMAP[to], to, int.from_bytes(data[4:12], "little"), outer_i, depth])
        elif pid == DBC:
            name = IX.get(data[:8])
            if name:
                d = dict(ix=name, depth=depth, outer=outer_i)
                if name in ("swap", "swap2", "swap2_with_transfer_hook") and len(accs) >= 12:
                    d.update(config=accs[1], pool=accs[2], in_acc=accs[3], out_acc=accs[4], base_mint=accs[7], quote_mint=accs[8],
                             user=accs[9], referral=(accs[12] if len(accs) > 12 and accs[12] != DBC else None), nacc=len(accs))
                    if name == "swap":
                        d["amount_in"], d["min_out"] = struct.unpack_from("<QQ", data, 8)
                    else:
                        d["a0"], d["a1"], d["mode"] = struct.unpack_from("<QQB", data, 8)
                elif name.startswith("initialize_virtual_pool"):
                    d.update(accs=accs[:12])
                else:
                    d.update(accs=accs[:6])
                dbc_ix.append(d)
            else:
                e = dec_event(data)
                if e:
                    e["outer"] = outer_i
                    dbc_ix.append(e)

    inner = {x["index"]: x["instructions"] for x in (meta.get("innerInstructions") or [])}
    for i, ix in enumerate(msg["instructions"]):
        pid = keys[ix["programIdIndex"]]
        data = b58d(ix["data"]) if ix.get("data") else b""
        accs = [keys[a] for a in ix["accounts"]]
        top.append(pid)
        progs.append(pid)
        handle(pid, accs, data, 1, i)
        for jx in inner.get(i, []):
            pid2 = keys[jx["programIdIndex"]]
            data2 = b58d(jx["data"]) if jx.get("data") else b""
            accs2 = [keys[a] for a in jx["accounts"]]
            progs.append(pid2)
            handle(pid2, accs2, data2, jx.get("stackHeight") or 2, i)
    tc = msg.get("transactionConfig")
    if tc:  # version-1 tx: compute budget lives in the message config; priorityFee = total lamports
        cul = tc.get("computeUnitLimit") or cul
        pf = tc.get("priorityFee")
        if pf and cul:
            cup = int(pf * 1_000_000 / cul)
        out["ldl"] = tc.get("loadedAccountsDataSizeLimit")
    out["prio"] = (meta.get("fee") or 0) - 5000 * out["nsig"]
    out.update(cul=cul, cup=cup, tips=tips, top=top, dbc=dbc_ix, progs=sorted(set(progs)))
    if meta.get("err"):
        em = None
        for l in (meta.get("logMessages") or []):
            if "Error Code:" in l:
                em = l.split("Error Code:")[1].split(".")[0].strip()
            elif "custom program error" in l and em is None:
                em = l.split("failed:")[-1].strip()[:60]
        out["errmsg"] = em
        # which program failed
        fp = None
        for l in (meta.get("logMessages") or []):
            if " failed" in l and l.startswith("Program "):
                fp = l.split()[1]
        out["errprog"] = fp
    # balances of the fee payer
    pre, post = meta.get("preBalances") or [], meta.get("postBalances") or []
    out["sol_delta"] = (post[0] - pre[0]) if pre else None
    out["sol_post"] = post[0] if post else None
    # token deltas by (owner, mint)
    tb = {}
    for side, arr in (("pre", meta.get("preTokenBalances") or []), ("post", meta.get("postTokenBalances") or [])):
        for x in arr:
            k = (x.get("owner"), x["mint"])
            amt = int(x["uiTokenAmount"]["amount"])
            tb.setdefault(k, [0, 0, x["uiTokenAmount"]["decimals"]])
            tb[k][0 if side == "pre" else 1] += amt
    out["tok"] = [[o, m, v[1] - v[0], v[2]] for (o, m), v in tb.items() if v[1] != v[0]]
    # SOL deltas of all signers / all accounts with big moves (for sweep detection)
    out["sol_moves"] = [[keys[i], post[i] - pre[i]] for i in range(min(len(pre), len(keys))) if abs(post[i] - pre[i]) >= 1_000_000][:24]
    return out
