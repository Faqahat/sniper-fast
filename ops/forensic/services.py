#!/usr/bin/env python3
"""Public-service exclusion: an address that is a public service must NEVER be blacklisted as an attack origin.
classify(addr, corpus=None) -> (cls, why) with cls in {"public", "operator"}:
  1. KNOWN: exchange hot wallets, Jito tip accounts, pump.fun program / fee / global accounts, routers and common programs.
     (Exchange labels as published by explorers; the owner should extend this list from what review turns up.)
  2. not a plain wallet: getAccountInfo owner != System Program (a PDA / program-owned account) -> public
  3. size: SOL balance >= BIG_SOL (exchange-sized) -> public
  4. fan-out (when a corpus is given = the resolver's chains of all wallets seen so far): it funds >= FAN_WALLETS distinct wallets
     on >= FAN_DAYS distinct days -> public ("funds everybody for weeks": a service, not a ring)
  else "operator" (a candidate origin; the owner reviews every addition).
Usage: python3 services.py ADDR [ADDR...]"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import frpc

SYSTEM = "11111111111111111111111111111111"
BIG_SOL = 20_000
FAN_WALLETS, FAN_DAYS = 40, 7

KNOWN = {
    # exchanges (hot / withdrawal wallets)
    "5tzFkiKscXHK5ZXCGbXZxdw7gTjjD1mBwuoFbhUvuAi9": "Binance hot wallet",
    "9WzDXwBbmkg8ZTbNMqUxvQRAyrZzDsGYdLVL9zYtAWWM": "Binance 2",
    "2ojv9BAiHUrvsm9gxDe7fJSzbNZSJcxZvf8dqmWGHG8S": "Binance 3",
    "3gd3dqgtJ4jWfBfLYTX67DALFetjc5iS72sCgRhCkW2u": "Binance 10",
    "53unSgGWqEWANcPYRF35B2Bgf8BkszUtcccKiXwGGLyr": "Binance.US",
    "H8sMJSCQxfKiFTCfDR3DUMLPwcRbM61LGFJ8N4dK3WjS": "Coinbase 1",
    "2AQdpHJ2JpcEgPiATUXjQxA8QmafFegfQwSLWSprPicm": "Coinbase 2",
    "GJRs4FwHtemZ5ZE9x3FNvJ8TMwitKTh21yxdRPqn7npE": "Coinbase hot wallet",
    "D89hHJT5Aqyx1trP6EnGY9jJUB3whgnq3aUvvCqedvzf": "Coinbase 4",
    "FWznbcNXWQuHTawe9RxvQ2LdCENssh12dsznf4RiouN5": "Kraken",
    "5VCwKtCXgCJ6kit5FybXjvriW3xELsFDhYrPSqtJNmcD": "OKX",
    "9un5wqE3q4oCjyrDkwsdD48KteCJitQX5978Vh7KKxHo": "OKX 2",
    "AC5RDfQFmDS1deWZos921JfqscXdByf8BKHs5ACWjtW2": "Bybit",
    "42brAgAVNzMBP7aaktPvAmBSPEkehnFQejiZc53EpJFd": "Bybit 2",
    "ASTyfSima4LLAdDgoFGkgqoKowG1LZFDr9fAQrg7iaJZ": "MEXC",
    "5PAhQiYdLBd6SVdjzBQDxUAEFyDdF5ExNPQfcscnPRj5": "MEXC 2",
    "u6PJ8DtQuPFnfmwHbGFULQ4u4EgjDiyYKjVEsynXq2w": "Gate.io",
    "BmFdpraQhkiDQE6SnfG5omcA1VwzqfXrwtNYBwWTymy6": "KuCoin",
    "88xTWZMeKfiTgbfEmPLdsUCQcZinwUfk25EBQZ21XMAZ": "HTX",
    "A77HErqtfN1hLLpvZ9pCtu66FEtM8BveoaKbbMoZ4RiR": "Bitget",
    "6FEVkH17P9y8Q9aCkDdPcMDjvj7SVxrTETaYEm8f51Jy": "Crypto.com",
    # Jito tip accounts
    "96gYZGLnJYVFmbjzopPSU6QiEV5fGqZNyN9nmNhvrZU5": "Jito tip", "HFqU5x63VTqvQss8hp11i4wVV8bD44PvwucfZ2bU7gRe": "Jito tip",
    "Cw8CFyM9FkoMi7K7Crf6HNQqf4uEMzpKw6QNghXLvLkY": "Jito tip", "ADaUMid9yfUytqMBgopwjb2DTLSokTSzL1zt6iGPaS49": "Jito tip",
    "DfXygSm4jCyNCybVYYK6DwvWqjKee8pbDmJGcLWNDXjh": "Jito tip", "ADuUkR4vqLUMWXxW9gh6D6L8pMSawimctcNZ5pGwDcEt": "Jito tip",
    "DttWaMuVvTiduZRnguLF7jNxTgiMBZ1hyAumKUiL2KRL": "Jito tip", "3AVi9Tg9Uo68tJfuvoKvqKNWKkC5wPdSSdeBnizKZ6jT": "Jito tip",
    # pump.fun
    "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P": "pump.fun program", "4wTV1YmiEkRvAtNtsSGPtUrqRYQMe5SKy2uB4Jjaxnjf": "pump.fun global",
    "Ce6TQqeHC9p8KetsN6JsjHK7UTZk7nasjjnr7XxXp9F1": "pump.fun event authority", "pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ": "pump fee program",
    "CebN5WGQ4jvEPvsVU4EoHEpgzq1VV7AbicfhtW4xC9iM": "pump fee", "62qc2CNXwrYqQScmEdiZFFAnJR262PxWEuNQtxfafNgV": "pump fee",
    "7VtfL8fvgNfhz17qKRMjzQEXgbdpnHHHQRh54R9jP2RJ": "pump fee", "7hTckgnGnLQR6sdH7YkqFTAA7VwTfYFaZ6EhEsU3saCX": "pump fee",
    "9rPYyANsfQZw3DnDmKE3YCQF5E8oD89UXoHn9JFEhJUz": "pump fee", "AVmoTthdrX6tKt4nDjco2D775W2YK3sDhxPcMmzUAmTY": "pump fee",
    "FWsW1xNtWHuDfo1Hy6sCo9RmzVRjhh5gk2Rk4bnfJnLz": "pump fee", "G5UZAVbAf46s7cKWoyKu8kYTip9DGTpbLZ2qa9Aq69dP": "pump fee",
    "39azUYFWPz3VHgKCf3VChUwbpURdCHRxjWVowf5jUJjg": "pump AMM", "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA": "pump AMM program",
    # routers / programs / wrapped SOL
    "JUP6LkbZbjS1jKKwapdHNy74zcZ3tLUZoi5QNyVTaV4": "Jupiter", "So11111111111111111111111111111111111111112": "wSOL",
    "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA": "SPL Token", "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb": "Token-2022",
    "ComputeBudget111111111111111111111111111111": "Compute Budget", SYSTEM: "System Program",
    "5Q544fKrFoe6tsEbD7S8EmxGTJYAKtTVhAW5Q5pge4j1": "Raydium AMM authority",
}


def classify(addr, corpus=None, rpc=True):
    if addr in KNOWN:
        return "public", "known: " + KNOWN[addr]
    if corpus is not None:
        st = corpus.get(addr)
        if st and st["wallets"] >= FAN_WALLETS and st["days"] >= FAN_DAYS:
            return "public", f"fan-out: funds {st['wallets']} wallets on {st['days']} days"
    if rpc:
        o = frpc.owner(addr)
        if o is not None and o[0] != SYSTEM:
            return "public", f"program-owned ({o[0][:8]})"
        b = frpc.balance(addr)
        if b is not None and b >= BIG_SOL * 1e9:
            return "public", f"balance {b / 1e9:,.0f} SOL"
    return "operator", "no public-service signal"


def corpus_stats(chains):
    """chains = {wallet: {"chain": [[addr, kind, hop, ...]], "day": "YYYY-MM-DD"}} -> {addr: {wallets, days}}"""
    w, d = {}, {}
    for wal, c in chains.items():
        for l in c.get("chain") or []:
            w.setdefault(l[0], set()).add(wal)
            if c.get("day"):
                d.setdefault(l[0], set()).add(c["day"])
    return {a: {"wallets": len(w[a]), "days": len(d.get(a, ()))} for a in w}


if __name__ == "__main__":
    for a in sys.argv[1:]:
        print(a, classify(a))
