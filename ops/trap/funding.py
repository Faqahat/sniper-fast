"""Funding-root resolver for create payers (RPC, cached, <= 1 request/s across processes). Never prints the RPC URL.

A payer of the operator is fresh: its first tx is a hub -> hop -> hop -> payer transfer signed by all three (payer not a signer).
resolve(payer) -> {'w', 'res': chain|other|busy|empty|err, 'root': fee payer of the funding tx, 'signers', 'hub': hub name|None,
                   'amt', 'fund_slot'}
Cache: /home/it/sniper-data/trap/fund_cache.jsonl (seeded read-only from trap5ak's fund.jsonl + payer_check.json).
"""
import os, json, time, hashlib, urllib.request, fcntl, threading

from core import HUBS

D = "/home/it/sniper-data/trap"
RPC_D = D + "/rpc"
CACHE = D + "/fund_cache.jsonl"
LOCK = RPC_D + "/.lock"
PUB = "https://api.mainnet-beta.solana.com"
TRAP5AK = "/home/it/sniper-data/plan1110/trap5ak"
_lk = threading.Lock()


def _url():
    p = os.path.expanduser("~/.config/sniper/ck_rpc_url")
    try:
        return open(p).read().strip()
    except OSError:
        return PUB


def _wait(min_dt=1.05):
    os.makedirs(RPC_D, exist_ok=True)
    with open(LOCK, "a+") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        f.seek(0); s = f.read().strip()
        last = float(s) if s else 0.0
        dt = time.time() - last
        if dt < min_dt:
            time.sleep(min_dt - dt)
        f.seek(0); f.truncate(); f.write(str(time.time())); f.flush()


def call(method, params, cache=True):
    if method == "getBlock":
        raise RuntimeError("getBlock not allowed")
    key = hashlib.sha1(json.dumps([method, params], sort_keys=True).encode()).hexdigest()
    p = f"{RPC_D}/{method}/{key[:2]}/{key}.json"
    if cache and os.path.exists(p):
        return json.load(open(p))
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
    urls = [_url(), PUB]
    for attempt in range(5):
        _wait()
        u = urls[0] if attempt < 3 else urls[1]
        try:
            req = urllib.request.Request(u, data=body, headers={"Content-Type": "application/json", "User-Agent": "rpc-client"})
            r = json.loads(urllib.request.urlopen(req, timeout=30).read())
            if "error" in r:
                time.sleep(1 + attempt); continue
            res = r["result"]
            if cache and res is not None:
                os.makedirs(os.path.dirname(p), exist_ok=True)
                json.dump(res, open(p + ".tmp", "w")); os.replace(p + ".tmp", p)
            return res
        except Exception:  # noqa: BLE001  (network errors: retry; the URL is never printed)
            time.sleep(1 + attempt)
    return None


def _flows(t):
    msg = t["transaction"]["message"]
    signers = [k["pubkey"] for k in msg["accountKeys"] if isinstance(k, dict) and k.get("signer")]
    ins = list(msg["instructions"])
    for inn in (t.get("meta") or {}).get("innerInstructions") or []:
        ins += inn["instructions"]
    fl = []
    for i in ins:
        p = i.get("parsed")
        if isinstance(p, dict) and i.get("program") == "system" and p.get("type") in ("transfer", "transferWithSeed", "createAccount", "createAccountWithSeed"):
            info = p["info"]
            fl.append((info.get("source"), info.get("destination") or info.get("newAccount"), info.get("lamports", 0)))
    return fl, signers


def check(w, hubs=HUBS):
    s = call("getSignaturesForAddress", [w, {"limit": 1000}], cache=False)
    if s is None:
        return {"w": w, "res": "err"}
    if len(s) >= 1000:
        return {"w": w, "res": "busy", "n": len(s)}
    if not s:
        return {"w": w, "res": "empty", "n": 0}
    out = {"w": w, "res": "other", "n": len(s), "first_slot": s[-1]["slot"]}
    for x in list(reversed(s))[:3]:
        t = call("getTransaction", [x["signature"], {"encoding": "jsonParsed", "maxSupportedTransactionVersion": 0, "commitment": "confirmed"}])
        if not t:
            continue
        fl, signers = _flows(t)
        inc = [(a, l) for a, b, l in fl if b == w and l > 1_000_000]
        if not inc:
            continue
        hub = next((hubs[q] for q in signers if q in hubs), None)
        if len(signers) >= 2 and w not in signers:
            out.update(res="chain", root=signers[0], signers=signers[:5], hub=hub, amt=inc[0][1], fund_slot=x["slot"])
            return out
        out.update(src=inc[0][0], signers=signers[:5], hub=hub, amt=inc[0][1], fund_slot=x["slot"])
        if hub:
            out["res"] = "chain"; out["root"] = signers[0]
        return out
    return out


class Resolver:
    def __init__(self, cache_path=CACHE, offline=False, hubs=HUBS):
        self.path = cache_path; self.offline = offline; self.hubs = hubs; self.c = {}; self.n_rpc = 0
        self._seed()
        if os.path.exists(cache_path):
            for l in open(cache_path):
                try:
                    r = json.loads(l); self.c[r["w"]] = r
                except Exception:  # noqa: BLE001
                    pass

    def _seed(self):
        f = TRAP5AK + "/fund.jsonl"
        if os.path.exists(f):
            for l in open(f):
                try:
                    r = json.loads(l)
                except Exception:  # noqa: BLE001
                    continue
                if r.get("res") == "chain3":
                    self.c[r["w"]] = {"w": r["w"], "res": "chain", "root": r.get("root"), "hub": self.hubs.get(r.get("root")), "amt": r.get("amt"),
                                      "fund_slot": r.get("fund_slot"), "seed": "trap5ak"}
        f = TRAP5AK + "/payer_check.json"
        if os.path.exists(f):
            for w, (hub, _m) in json.load(open(f)).get("found", {}).items():
                self.c.setdefault(w, {"w": w, "res": "chain", "root": None, "hub": hub, "seed": "trap5ak_payer_check"})

    def __call__(self, payer, slot=None):
        with _lk:
            r = self.c.get(payer)
            if r is not None:
                return r
            if self.offline:
                return {"w": payer, "res": "offline"}
            r = check(payer, self.hubs); self.n_rpc += 1
            r["t"] = time.time()
            self.c[payer] = r
            if r["res"] != "err":
                os.makedirs(os.path.dirname(self.path), exist_ok=True)
                with open(self.path, "a") as f:
                    f.write(json.dumps(r) + "\n")
            return r
