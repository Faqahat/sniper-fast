#!/usr/bin/env python3
"""forensic RPC client: read-only, disk-cached, rate-limited per endpoint across processes (flock).
Endpoints: "ck" = Constant-K (URL read from ~/.config/sniper/ck_rpc_url, never printed), "pub" = api.mainnet-beta.solana.com.
Only getSignaturesForAddress / getTransaction / getBalance / getAccountInfo are used (never getBlock).
ROUTING (measured 11-10): Constant-K is NOT an archive: getTransaction is empty before ~slot 466.3M (~4 days) and
getSignaturesForAddress returns a silently TRUNCATED history (a wallet with 1,000+ public signatures came back with 0). A truncated
history looks like "history start reached" to the resolver = a wrong chain. So: getSignaturesForAddress ALWAYS on the public
endpoint; getTransaction on Constant-K first, the public endpoint when Constant-K has nothing; balances / account info on Constant-K.
Env: FORENSIC_CK = 1 | 0 (use Constant-K at all; default 1); FORENSIC_RPS_CK (default 1.0), FORENSIC_RPS_PUB (default 2.0) calls/s;
     FORENSIC_CACHE = cache dir (default /home/it/sniper-data/plan1110/forensic/rpc)."""
import os, json, time, hashlib, urllib.request, fcntl

CACHE = os.environ.get("FORENSIC_CACHE", "/home/it/sniper-data/plan1110/forensic/rpc")
PUB = "https://api.mainnet-beta.solana.com"
RPS = {"ck": float(os.environ.get("FORENSIC_RPS_CK", "1.0")), "pub": float(os.environ.get("FORENSIC_RPS_PUB", "2.0"))}
USE_CK = os.environ.get("FORENSIC_CK", "1") == "1"
ALLOWED = {"getSignaturesForAddress", "getTransaction", "getBalance", "getAccountInfo"}
STATS = {"calls": 0, "cached": 0, "errors": 0}


def _url(ep):
    if ep == "pub":
        return PUB
    return open(os.path.expanduser("~/.config/sniper/ck_rpc_url")).read().strip()


def _wait(ep):
    os.makedirs(CACHE, exist_ok=True)
    with open(f"{CACHE}/.lock_{ep}", "a+") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        f.seek(0)
        s = f.read().strip()
        last = float(s) if s else 0.0
        gap = 1.0 / RPS[ep]
        dt = time.time() - last
        if dt < gap:
            time.sleep(gap - dt)
        f.seek(0); f.truncate(); f.write(repr(time.time())); f.flush()


def _free(ep):
    """True when the endpoint's next call slot is already open (no wait)"""
    try:
        s = open(f"{CACHE}/.lock_{ep}").read().strip()
        return time.time() - float(s or 0) >= 1.0 / RPS[ep]
    except Exception:
        return True


def _path(method, params):
    key = hashlib.sha1(json.dumps([method, params], sort_keys=True).encode()).hexdigest()
    return f"{CACHE}/{method}/{key[:2]}/{key}.json"


def cached(method, params):
    p = _path(method, params)
    return os.path.exists(p)


CK_FLOOR = 466_400_000     # Constant-K had no tx before ~466.3M on 11-10 (a rolling ~7-day window); older slots go to the public endpoint
CK_TRUST = 466_600_000     # a Constant-K history that ENDS (start reached) after this slot is trusted (born ~20 h inside its window)


def call(method, params, ep=None, cache=True, _old=False):
    """-> the result (None for a null result / a failure after retries). Failures and null results are not cached."""
    assert method in ALLOWED, method
    p = _path(method, params)
    if cache and os.path.exists(p):
        STATS["cached"] += 1
        try:
            return json.load(open(p))["r"]
        except Exception:
            pass
    if ep is None:
        if method == "getSignaturesForAddress" or not USE_CK or (method == "getTransaction" and _old):
            ep = "pub"
        elif method == "getTransaction":
            # recent tx: whichever endpoint is free now (Constant-K first), the other one when it has nothing
            first = "ck" if _free("ck") or not _free("pub") else "pub"
            r = _call(method, params, first)
            if r is None:
                r = _call(method, params, "pub" if first == "ck" else "ck")
            if cache and r is not None:
                _save(p, r)
            return r
        else:
            ep = "ck"
    r = _call(method, params, ep)
    if cache and r is not None:
        _save(p, r)
    return r


def _save(p, res):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    tmp = f"{p}.tmp{os.getpid()}"
    json.dump({"r": res, "t": int(time.time())}, open(tmp, "w"))
    os.replace(tmp, p)


def _call(method, params, ep):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
    for attempt in range(6):
        _wait(ep)
        STATS["calls"] += 1
        try:
            req = urllib.request.Request(_url(ep), data=body, headers={"Content-Type": "application/json", "User-Agent": "rpc-client"})
            r = json.loads(urllib.request.urlopen(req, timeout=40).read())
        except Exception as e:
            STATS["errors"] += 1
            time.sleep(min(30, 2 * (attempt + 1)))
            continue
        if "error" in r:
            STATS["errors"] += 1
            msg = str(r["error"])
            if "429" in msg or "-32429" in msg or "rate" in msg.lower() or "timeout" in msg.lower() or attempt < 2:
                time.sleep(min(30, 3 * (attempt + 1)))
                continue
            return None
        return r.get("result")
    return None


def sigs(addr, before=None, until=None, limit=1000, ep=None, cache=True):
    """one page of getSignaturesForAddress (newest first). A page without `before` is a snapshot of 'now' (cached: the first ask)."""
    o = {"limit": limit, "commitment": "confirmed"}
    if before:
        o["before"] = before
    if until:
        o["until"] = until
    params = [addr, o]
    p = _path("getSignaturesForAddress", params)
    r = None
    if cache and os.path.exists(p):
        r = call("getSignaturesForAddress", params, cache=True)
    elif ep is None and USE_CK and _free("ck"):
        # Constant-K only when its answer cannot be a truncated history: a full page reaching no further back than CK_FLOOR,
        # or a history end (start reached) younger than CK_TRUST (a wallet born well inside its window)
        q = _call("getSignaturesForAddress", params, "ck")
        if q and ((len(q) >= limit and q[-1]["slot"] >= CK_FLOOR) or (len(q) < limit and q[-1]["slot"] >= CK_TRUST)):
            r = q
            STATS["ck_sigs"] = STATS.get("ck_sigs", 0) + 1
            if cache:
                _save(p, r)
    if r is None:
        r = call("getSignaturesForAddress", params, ep=ep, cache=cache)
    if r is None:
        raise RuntimeError(f"getSignaturesForAddress failed for {addr}")   # never read a failure as an empty history
    return r


def tx(sig, slot=None, ep=None, strict=False):
    """a jsonParsed tx; slot (when known) < CK_FLOOR skips Constant-K. strict: a missing tx raises"""
    t = call("getTransaction", [sig, {"encoding": "jsonParsed", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}], ep=ep,
             _old=bool(slot and slot < CK_FLOOR))
    if t is None and strict:
        raise RuntimeError(f"getTransaction failed for {sig[:12]}")
    return t


def balance(addr, ep=None):
    r = call("getBalance", [addr, {"commitment": "confirmed"}], ep=ep)
    return (r or {}).get("value") if isinstance(r, dict) else r


def owner(addr, ep=None):
    r = call("getAccountInfo", [addr, {"encoding": "base64", "dataSlice": {"offset": 0, "length": 0}}], ep=ep)
    v = (r or {}).get("value") if isinstance(r, dict) else None
    return None if v is None else (v.get("owner"), v.get("executable"))


# ---- parsed-tx helpers ----------------------------------------------------------------------------------------------
def keys(t):
    return [k["pubkey"] if isinstance(k, dict) else k for k in t["transaction"]["message"]["accountKeys"]]


def signers(t):
    return [k["pubkey"] for k in t["transaction"]["message"]["accountKeys"] if isinstance(k, dict) and k.get("signer")]


def all_ix(t):
    ixs = list(t["transaction"]["message"]["instructions"])
    for g in (t.get("meta") or {}).get("innerInstructions") or []:
        ixs += g["instructions"]
    return ixs


def sol_in(t, addr):
    """incoming SOL to addr (psfund.rs sol_in): [(source, lamports)], outer then inner instructions"""
    out = []
    if not t:
        return out
    for ix in all_ix(t):
        p = ix.get("parsed")
        if not isinstance(p, dict):
            continue
        info = p.get("info") or {}
        ty = p.get("type")
        if ty in ("transfer", "transferWithSeed") and info.get("destination") == addr and "lamports" in info:
            out.append((info.get("source"), int(info["lamports"])))
        elif ty in ("createAccount", "createAccountWithSeed") and info.get("newAccount") == addr:
            out.append((info.get("source"), int(info.get("lamports", 0))))
    return out


def sol_in_wide(t, addr):
    """sol_in plus the funding paths the engine's resolver misses: an SPL closeAccount whose destination is addr (the WSOL
    create -> sync -> close trick: lamports = the closed account's balance before the tx), and, when nothing parsed explains a
    rise of addr's balance, the fee payer whose balance fell by at least that much (source = the payer)"""
    out = sol_in(t, addr)
    if not t:
        return out
    m = t.get("meta") or {}
    ks = keys(t)
    pre, post = m.get("preBalances") or [], m.get("postBalances") or []
    idx = {k: i for i, k in enumerate(ks)}
    for ix in all_ix(t):
        p = ix.get("parsed")
        if isinstance(p, dict) and p.get("type") == "closeAccount" and (p.get("info") or {}).get("destination") == addr:
            acc = p["info"].get("account")
            i = idx.get(acc)
            lam = pre[i] if i is not None and i < len(pre) else 0
            src = p["info"].get("owner") or acc
            if src != addr and lam:
                out.append((src, int(lam)))
    if not out and addr in idx:
        i = idx[addr]
        rise = post[i] - pre[i] if i < len(pre) else 0
        if rise >= 50_000_000:
            sg = signers(t)
            if sg and sg[0] != addr:
                j = idx[sg[0]]
                if pre[j] - post[j] >= rise:
                    out.append((sg[0], int(rise)))
    return out


def sol_flows(t):
    """all system SOL moves: [(src, dst, lamports)]"""
    fl = []
    if not t:
        return fl
    for ix in all_ix(t):
        p = ix.get("parsed")
        if isinstance(p, dict) and ix.get("program") == "system" and p.get("type") in ("transfer", "transferWithSeed", "createAccount", "createAccountWithSeed"):
            info = p["info"]
            fl.append((info.get("source"), info.get("destination") or info.get("newAccount"), int(info.get("lamports", 0))))
    return fl


def token_moves(t, mint=None):
    """owner-level token balance change per (owner, mint) from pre/post token balances: {(owner, mint): raw delta}"""
    m = (t or {}).get("meta") or {}
    pre, post = {}, {}
    for b in m.get("preTokenBalances") or []:
        if mint and b.get("mint") != mint:
            continue
        pre[(b.get("owner"), b.get("mint"))] = pre.get((b.get("owner"), b.get("mint")), 0) + int(b["uiTokenAmount"]["amount"])
    for b in m.get("postTokenBalances") or []:
        if mint and b.get("mint") != mint:
            continue
        post[(b.get("owner"), b.get("mint"))] = post.get((b.get("owner"), b.get("mint")), 0) + int(b["uiTokenAmount"]["amount"])
    return {k: post.get(k, 0) - pre.get(k, 0) for k in set(pre) | set(post) if post.get(k, 0) != pre.get(k, 0)}


def cu_price(t):
    """compute-budget SetComputeUnitPrice (micro-lamports) and limit from the outer instructions (raw data)"""
    cup = cul = None
    for ix in t["transaction"]["message"]["instructions"]:
        if ix.get("programId") != "ComputeBudget111111111111111111111111111111":
            continue
        d = ix.get("data")
        if not d:
            continue
        raw = _b58d(d)
        if not raw:
            continue
        if raw[0] == 3 and len(raw) >= 9:
            cup = int.from_bytes(raw[1:9], "little")
        elif raw[0] == 2 and len(raw) >= 5:
            cul = int.from_bytes(raw[1:5], "little")
    return cup, cul


_B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"


def _b58d(s):
    n = 0
    for c in s:
        i = _B58.find(c)
        if i < 0:
            return None
        n = n * 58 + i
    b = n.to_bytes((n.bit_length() + 7) // 8, "big") if n else b""
    return b"\0" * (len(s) - len(s.lstrip("1"))) + b
