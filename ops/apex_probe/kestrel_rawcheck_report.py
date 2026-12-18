import json, sys, collections
R=[json.loads(l) for l in open(sys.argv[1])]
C={}
for l in open(sys.argv[2]):
    d=json.loads(l); C[d["mint"]]=d
ok=lambda k: sum(1 for r in R if k(r))
E=[r for r in R if "err" in r]; R=[r for r in R if "err" not in r]
print("n",len(R),"errs",collections.Counter(r["err"] for r in E))
S=[r for r in R if r["sol_quote"] and not r["mayhem"]]
print("SOL non-mayhem", len(S))
for nm,R2 in (("all",R),("sol",S)):
    print(nm, "fee exact", sum(r["fee"]==r["fee_truth"] for r in R2), "cp0 exact", sum(r["cp0"]==r["cp0_truth"] for r in R2), "ixn exact", sum(r["ixn"]==r["ixn_truth"] for r in R2),
          "user ok", sum(r["user"]==r["ev_user"] for r in R2), "creator ok", sum(r["creator"]==r["ev_creator"] for r in R2),
          "meta ok", sum((r["name"],r["sym"],r["uri"])==(C[r["mint"]]["rec"]["name"],C[r["mint"]]["rec"]["symbol"],C[r["mint"]]["rec"]["uri"]) for r in R2))
print(collections.Counter(r["dev_src"] for r in S), collections.Counter((r["dev_src"], r["cp0"]==r["cp0_truth"]) for r in S))
for r in S:
    if r["fee"]!=r["fee_truth"]: print("FEE", r["mint"][:8], r["fee"], r["fee_truth"], r["cul"], r["cup"], r["v1"], r["ns"])
for r in S[:400]:
    if r["cp0"]!=r["cp0_truth"]: print("CP", r["mint"][:8], r["cp0"], r["cp0_truth"], r["dev_src"], "rel %.2e" % ((r["cp0"]-r["cp0_truth"])/(1e15-r["cp0_truth"]+1)))
n=0
for r in S:
    if r["ixn"]!=r["ixn_truth"] and n<12: n+=1; print("IX", r["mint"][:8], r["ix_src"], "\n   pred", " ".join(r["ixn"]), "\n   true", " ".join(r["ixn_truth"]))
