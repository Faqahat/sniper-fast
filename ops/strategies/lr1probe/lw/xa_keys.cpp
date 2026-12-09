// xa_keys.cpp = xa.cpp (DUMPX-A, 12-07) + the full key table (dip72, 12-09). Decoder core copied from sniper-react2-1205/src/ext.cpp (which copied sniper-haqq6trig-1204/src/extract3.cpp);
// extended to ALL pump-family venues. READ ONLY on the tape.  usage: xa <run_dir> <out_prefix>
// Streams every closed txs/*.jsonl.gz chunk of one recorder run into:
//   <out>.tr.bin   one row per successful trade event: venue 0 = pump curve SOL quote, 1 = PumpSwap pool (any quote), 2 = pump curve non-SOL quote (V3)
//   <out>.fl.bin   one row per FAILED tx x mint (up to 4 mints per tx): rival / bot tries (wrappers included)
//   <out>.keys.bin u64 key-hash table (first 8 bytes of the pubkey, little endian = h64 of sniper-ideas common.py); row ids index this table
// Single thread, files in name order -> deterministic.
#include <zlib.h>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <cstdlib>
#include <string>
#include <vector>
#include <algorithm>
#include <unordered_map>
#include <dirent.h>

typedef std::string Key;
static int8_t B58T[256], B64T[256];
static void init_tables() {
  memset(B58T, -1, sizeof B58T); memset(B64T, -1, sizeof B64T);
  const char* a = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  for (int k = 0; k < 58; k++) B58T[(unsigned char)a[k]] = k;
  const char* b = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  for (int k = 0; k < 64; k++) B64T[(unsigned char)b[k]] = k;
}
static Key b58dec(const char* p, size_t n) {
  uint32_t w[10] = {0};
  for (size_t k = 0; k < n; k++) {
    int v = B58T[(unsigned char)p[k]]; if (v < 0) break;
    uint64_t c = v;
    for (int q = 0; q < 8; q++) { uint64_t t = (uint64_t)w[q] * 58 + c; w[q] = (uint32_t)t; c = t >> 32; }
  }
  Key out(32, 0);
  for (int q = 0; q < 8; q++) for (int r = 0; r < 4; r++) out[31 - (q * 4 + r)] = (char)((w[q] >> (8 * r)) & 0xff);
  return out;
}
static int b64dec(const char* p, size_t n, uint8_t* out, int cap) {
  uint32_t acc = 0; int bits = 0, len = 0;
  for (size_t k = 0; k < n && len < cap; k++) {
    int v = B64T[(unsigned char)p[k]]; if (v < 0) break;
    acc = (acc << 6) | v; bits += 6;
    if (bits >= 8) { bits -= 8; out[len++] = (acc >> bits) & 0xff; }
  }
  return len;
}
static inline uint64_t rd64(const uint8_t* p) { uint64_t v; memcpy(&v, p, 8); return v; }
static const char* find(const char* p, const char* end, const char* pat, size_t n) { return (const char*)memmem(p, end - p, pat, n); }
#define FIND(p, lit) find(p, end, lit, sizeof(lit) - 1)
static inline uint64_t num(const char* p, const char** q = nullptr) { uint64_t v = 0; while (*p >= '0' && *p <= '9') v = v * 10 + (*p++ - '0'); if (q) *q = p; return v; }
static inline int64_t snum(const char* p, const char** q) { bool neg = false; if (*p == '-') { neg = true; p++; } int64_t v = num(p, q); return neg ? -v : v; }
static void quoted_list(const char* p, const char* end, std::vector<std::pair<const char*, size_t>>& out) {
  out.clear();
  while (p < end && *p != ']') {
    if (*p == '"') { const char* q = (const char*)memchr(p + 1, '"', end - p - 1); if (!q) break; out.push_back({p + 1, (size_t)(q - p - 1)}); p = q + 1; }
    else p++;
  }
}

#pragma pack(push,1)
struct R {               // 64 bytes
  uint32_t s; uint16_t i; uint8_t j, venue;
  uint8_t flags;          // bit0 buy, bit1 user==creator (curves), bit2 pool quote amount seen as a SOL delta (SOL pool), bit3 multi-signer tx
  uint8_t nev; uint16_t fbp;   // pump-family events in tx; total fee bps (protocol+creator / lp+protocol+creator)
  uint32_t mint, pool, user, payer, quote;   // key-table ids; quote = 0xFFFFFFFF for SOL-quoted curve
  float qa;               // user quote amount: buy = paid incl. fees, sell = received net of fees (raw quote units; lamports for SOL)
  float base;             // token amount (raw)
  float qres, bres;       // reserves AFTER the trade (curves: virtual reserves of the event; pools: pool reserves + this trade)
  float ubal;             // user's token balance of this mint after the tx (from tb; -1 if not found)
  float sdp;              // fee payer SOL delta (lamports)
  uint32_t fee, cup, tip; // tx fee lamports, CU price (micro-lamports, 0xFFFFFFFF = null), tips lamports
};
struct F { uint32_t s; uint32_t mint; uint16_t n, np, imin; };   // 14 bytes: failed txs aggregated per (slot, mint): count, distinct payers (cap 255), first block idx
#pragma pack(pop)

static const uint8_t DISC[8] = {0xbd, 0xdb, 0x7f, 0xd3, 0x4e, 0xe6, 0x61, 0xee};
static const uint8_t DB[8] = {103,244,82,31,44,245,119,119}, DS[8] = {62,47,55,10,165,3,220,42};
static const char* PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P";
static const char* PAMM = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";
static std::unordered_map<uint64_t, uint32_t> KID; static std::vector<uint64_t> KTAB;
static uint32_t kid_h(uint64_t h) { auto it = KID.find(h); if (it != KID.end()) return it->second; uint32_t n = KTAB.size(); KID.emplace(h, n); KTAB.push_back(h); return n; }
// dip72 copy: also the FULL 32-byte key of every id (keys32.bin, aligned with keys.bin) for the engine's wallet table
static std::vector<Key> KFULL;
static uint32_t kid(const Key& k) { uint64_t h; memcpy(&h, k.data(), 8); size_t before = KTAB.size(); uint32_t id = kid_h(h); if (KTAB.size() > before) { while (KFULL.size() + 1 < KTAB.size()) KFULL.push_back(Key(32, 0)); KFULL.push_back(k); } return id; }
static uint32_t kid_s(const char* p, size_t n) { return kid(b58dec(p, n)); }
struct FAg { uint16_t n, imin; std::vector<uint32_t> pay; };
static std::unordered_map<uint64_t, FAg> FMAP;
static std::vector<R> OUT; static std::vector<F> FOUT; static uint64_t NL = 0, NBAD = 0, NFAIL = 0, NTRUNC = 0;

struct TB { const char* m0; size_t ml; const char* o0; size_t ol; uint64_t pre, post; };
static void parse_tb(const char* tbp, const char* end, std::vector<TB>& out) {
  out.clear(); if (!tbp) return;
  const char* r = tbp + 6; const char* q;
  while (r < end && *r == '[') {
    const char* m0 = r + 2; const char* m1 = (const char*)memchr(m0, '"', end - m0); if (!m1) break;
    TB t{}; t.m0 = m0; t.ml = m1 - m0;
    if (m1[2] == 'n') { t.o0 = nullptr; t.ol = 0; q = m1 + 2 + 4; }
    else { t.o0 = m1 + 3; const char* o1 = (const char*)memchr(t.o0, '"', end - t.o0); if (!o1) break; t.ol = o1 - t.o0; q = o1 + 1; }
    t.pre = num(q + 1, &q); t.post = num(q + 1, &q); if (*q != ']') break;
    out.push_back(t); q++; if (*q == ',') q++; r = q;
  }
}

static void parse_line(const char* p, const char* end) {
  NL++;
  if (end - p < 50 || memcmp(p, "{\"s\":", 5)) { NBAD++; return; }
  const char* q;
  uint32_t s = num(p + 5, &q);
  if (memcmp(q, ",\"i\":", 5)) { NBAD++; return; }
  uint32_t ti = num(q + 5, &q);
  const char* x = FIND(q, "\"err\":"); if (!x) { NBAD++; return; }
  const char* errp = x + 6; bool ok = !memcmp(errp, "null", 4);
  x = FIND(errp, ",\"fee\":"); if (!x) { NBAD++; return; }
  uint64_t fee = num(x + 7, &q);
  uint64_t cup = 0xFFFFFFFFu;
  x = FIND(q, "\"cup\":"); if (x && x[6] != 'n') cup = std::min<uint64_t>(num(x + 6, &q), 0xFFFFFFFEu);
  x = FIND(q, "\"signers\":["); if (!x) { NBAD++; return; }
  const char* sp = x + 11; if (*sp != '"') return;
  const char* se = (const char*)memchr(sp + 1, '"', end - sp - 1); if (!se) return;
  const char* paystr = sp + 1; size_t paylen = se - sp - 1;
  bool multisig = se[1] == ',';
  if (!ok) {
    NFAIL++;
    const char* mp = FIND(se, "\"mints\":["); if (!mp) return;
    static std::vector<std::pair<const char*, size_t>> ms; quoted_list(mp + 9, end, ms);
    if (ms.empty()) return;
    uint32_t pay = kid_s(paystr, paylen); int k = 0;
    for (auto& m : ms) { if (k++ >= 4) break; if (m.second < 32) continue;
      uint32_t mid = kid_s(m.first, m.second); uint64_t key = ((uint64_t)s << 32) | mid;
      auto it = FMAP.find(key);
      if (it == FMAP.end()) { FAg a; a.n = 1; a.imin = (uint16_t)std::min<uint32_t>(ti, 65535); a.pay.push_back(pay); FMAP.emplace(key, a); }
      else { FAg& a = it->second; if (a.n < 65535) a.n++; if (ti < a.imin) a.imin = ti; if (a.pay.size() < 255 && std::find(a.pay.begin(), a.pay.end(), pay) == a.pay.end()) a.pay.push_back(pay); } }
    return;
  }
  static std::vector<std::pair<const char*, size_t>> evs;
  const char* pg = FIND(se, "\"progs\":["); if (!pg) return;
  const char* ixn = FIND(pg, "\"ixn\":["); if (!ixn) return;
  bool has_pump = find(pg, ixn, PUMP, 43) != nullptr, has_amm = find(pg, ixn, PAMM, 43) != nullptr;
  if (!has_pump && !has_amm) return;
  const char* evp = FIND(ixn, "\"ev\":["); if (!evp) return;
  quoted_list(evp + 6, end, evs);
  if (evs.empty()) return;
  const char* tbp = FIND(evp, "\"tb\":[");
  const char* sdq = tbp ? FIND(tbp, "\"sd\":[") : FIND(evp, "\"sd\":[");
  uint64_t tip = 0; const char* tp = sdq ? FIND(sdq, "\"tips\":[") : nullptr;
  if (tp) { const char* r = tp + 8; while (r < end && *r == '[') { const char* cm = (const char*)memchr(r + 2, ',', end - r - 2); if (!cm) break; tip += num(cm + 1, &q); if (*q != ']') break; q++; if (*q == ',') q++; r = q; } }
  int64_t sdp = 0; static std::vector<int64_t> deltas; deltas.clear();
  if (sdq) { const char* r = sdq + 6; while (r < end && *r == '[') { const char* k0 = r + 2; const char* k1 = (const char*)memchr(k0, '"', end - k0); if (!k1) break; int64_t v = snum(k1 + 2, &q);
      if ((size_t)(k1 - k0) == paylen && !memcmp(k0, paystr, paylen)) sdp = v; deltas.push_back(v); if (*q != ']') break; q++; if (*q == ',') q++; r = q; } }
  static std::vector<TB> tbs; parse_tb(tbp, end, tbs);
  static std::vector<Key> tbm, tbo; tbm.clear(); tbo.clear();
  for (auto& tb : tbs) { tbm.push_back(b58dec(tb.m0, tb.ml)); tbo.push_back(tb.o0 ? b58dec(tb.o0, tb.ol) : Key()); }
  int nev = 0; static uint8_t raw[1400];
  static std::vector<R> rows; rows.clear();
  static std::vector<Key> umint, uuser; umint.clear(); uuser.clear();
  uint32_t payer = 0xFFFFFFFFu;
  int j = 0;
  for (auto& e : evs) {
    if (e.second < 150) continue;
    int n = b64dec(e.first, std::min<size_t>(e.second, 1860), raw, 1400);
    if (n < 113) continue;
    R t{}; t.s = s; t.i = (uint16_t)std::min<uint32_t>(ti, 65535); t.fee = std::min<uint64_t>(fee, 0xFFFFFFFFu); t.cup = cup;
    t.tip = std::min<uint64_t>(tip, 0xFFFFFFFFu); t.sdp = (float)sdp; t.ubal = -1.f;
    if (multisig) t.flags |= 8;
    Key km, ku;
    if (!memcmp(raw, DISC, 8)) {
      nev++;
      if (n < 249) { j++; continue; }
      uint64_t vsol = rd64(raw + 97);
      km = Key((const char*)raw + 8, 32); ku = Key((const char*)raw + 57, 32);
      bool buy = raw[56] == 1; if (buy) t.flags |= 1;
      Key kc((const char*)raw + 177, 32); if (kc == ku) t.flags |= 2;
      uint64_t f1 = rd64(raw + 169), cf = (n >= 225) ? rd64(raw + 217) : 0; uint64_t b1 = rd64(raw + 161), cb = (n >= 217) ? rd64(raw + 209) : 0;
      t.fbp = (uint16_t)std::min<uint64_t>(b1 + cb, 65535);
      t.base = (float)rd64(raw + 48);
      if (vsol != 0) {           // SOL-quoted curve
        t.venue = 0; t.quote = 0xFFFFFFFFu;
        uint64_t sol = rd64(raw + 40);
        t.qa = (float)(buy ? sol + f1 + cf : (sol > f1 + cf ? sol - f1 - cf : 0));
        t.qres = (float)vsol; t.bres = (float)rd64(raw + 105);
      } else {                   // non-SOL quote (V3 layout, decoder from react2 ext.cpp)
        if (n <= 266) { j++; continue; }
        uint32_t L; memcpy(&L, raw + 258, 4); size_t off = 262 + (size_t)L; if (L >= 64 || off + 37 >= (size_t)n) { j++; continue; }
        uint32_t nv; memcpy(&nv, raw + off + 33, 4); size_t qq = off + 37 + 34 * (size_t)nv; if (nv > 16 || qq + 56 > (size_t)n) { j++; continue; }
        t.venue = 2; t.quote = kid(Key((const char*)raw + qq, 32));
        uint64_t qa = rd64(raw + qq + 32);
        t.qa = (float)(buy ? qa + f1 + cf : (qa > f1 + cf ? qa - f1 - cf : 0));
        t.qres = (float)rd64(raw + qq + 40); t.bres = (float)rd64(raw + 105);
      }
    } else if (!memcmp(raw, DB, 8) || !memcmp(raw, DS, 8)) {
      if (n < 8 + 176) continue;
      nev++;
      t.venue = 1; bool buy = !memcmp(raw, DB, 8); if (buy) t.flags |= 1;
      ku = Key((const char*)raw + 8 + 144, 32);
      Key pool((const char*)raw + 8 + 112, 32); t.pool = kid(pool); bool found = false;
      for (size_t z = 0; z < tbs.size(); z++) if (tbo[z] == pool) { km = tbm[z]; found = true; break; }
      // tb lists the pool's token accounts (base and quote); the base is the pump mint: prefer a mint ending in "pump" if two found
      if (found) { for (size_t z = 0; z < tbs.size(); z++) if (tbo[z] == pool && tbs[z].ml >= 4 && !memcmp(tbs[z].m0 + tbs[z].ml - 4, "pump", 4)) { km = tbm[z]; break; } }
      uint64_t base = rd64(raw + 8 + 8), bres0 = rd64(raw + 8 + 40), qres0 = rd64(raw + 8 + 48), qa = rd64(raw + 8 + 56), uq = rd64(raw + 8 + 104);
      t.base = (float)base; t.qa = (float)uq;
      // pool reserves in the event are BEFORE the trade; store AFTER: buy takes base out, puts quote_amount_in (+lp fee stays in pool, ignored) in
      if (buy) { t.bres = (float)(bres0 - std::min(bres0, base)); t.qres = (float)(qres0 + qa); }
      else     { t.bres = (float)(bres0 + base); t.qres = (float)(qres0 > qa ? qres0 - qa : 0); }
      uint64_t lpbp = rd64(raw + 8 + 64), pbp = rd64(raw + 8 + 80), cbp = (n >= 8 + 352) ? rd64(raw + 8 + 336) : 0;
      if (cbp > 1000) cbp = 0;
      t.fbp = (uint16_t)std::min<uint64_t>(lpbp + pbp + cbp, 65535);
      uint64_t a = uq; for (int64_t d : deltas) { uint64_t ad = d < 0 ? -d : d; if (a > 1000 && ad > a - a / 50 && ad < a + a / 50) { t.flags |= 4; break; } }
      t.quote = 0xFFFFFFFEu;      // pool quote mint resolved later from tb (not needed when flag 4)
      if (!found) { NTRUNC++; }
    } else continue;
    if (payer == 0xFFFFFFFFu) payer = kid_s(paystr, paylen);
    t.payer = payer; t.j = j;
    if (!km.empty()) t.mint = kid(km); else t.mint = 0xFFFFFFFFu;
    t.user = kid(ku);
    umint.push_back(km); uuser.push_back(ku);
    rows.push_back(t); j++;
  }
  // user token balance after the tx
  for (size_t k = 0; k < rows.size(); k++) {
    if (umint[k].empty()) continue;
    for (size_t z = 0; z < tbs.size(); z++) if (tbm[z] == umint[k] && tbo[z] == uuser[k]) { rows[k].ubal = (float)tbs[z].post; break; }
  }
  for (auto& t : rows) { t.nev = (uint8_t)std::min(nev, 255); OUT.push_back(t); }
}
static bool process_file(const std::string& path) {
  gzFile g = gzopen(path.c_str(), "rb"); if (!g) { fprintf(stderr, "cannot open %s\n", path.c_str()); return false; }
  gzbuffer(g, 1 << 18);
  std::vector<char> buf(1 << 22); size_t have = 0; bool okf = true;
  while (true) {
    if (have == buf.size()) buf.resize(buf.size() * 2);
    int n = gzread(g, buf.data() + have, std::min<size_t>(buf.size() - have, 1 << 21));
    if (n < 0) { okf = false; break; }
    if (n == 0) break;
    have += n;
    char* st = buf.data(); char* end = buf.data() + have; char* nl;
    while ((nl = (char*)memchr(st, '\n', end - st))) { parse_line(st, nl); st = nl + 1; }
    have = end - st; memmove(buf.data(), st, have);
  }
  int errn = 0; gzerror(g, &errn); if (errn != Z_OK && errn != Z_STREAM_END) okf = false;
  gzclose(g); return okf;
}
int main(int argc, char** argv) {
  if (argc < 3) { fprintf(stderr, "usage: xa <run_dir> <out_prefix> [max_files]\n"); return 2; }
  init_tables();
  std::string dir = std::string(argv[1]) + "/txs", out = argv[2];
  size_t maxf = argc > 3 ? atoi(argv[3]) : 1u << 30;
  std::vector<std::string> files;
  DIR* d = opendir(dir.c_str()); if (!d) { perror("opendir"); return 1; }
  while (auto e = readdir(d)) { std::string n = e->d_name; if (n.size() > 3 && n.substr(n.size() - 3) == ".gz") files.push_back(dir + "/" + n); }
  closedir(d); std::sort(files.begin(), files.end());
  if (files.size() > maxf) files.resize(maxf);
  FILE* ft = fopen((out + ".tr.bin").c_str(), "wb"); FILE* ff = fopen((out + ".fl.bin").c_str(), "wb"); if (!ft || !ff) { perror("fopen"); return 1; }
  uint64_t nt = 0, nf = 0; int nbadf = 0;
  for (auto& f : files) {
    bool okf = process_file(f);
    if (!okf) { nbadf++; fprintf(stderr, "chunk not closed / corrupt, dropped: %s\n", f.c_str()); OUT.clear(); FMAP.clear(); continue; }
    for (auto& kv : FMAP) { F x; x.s = kv.first >> 32; x.mint = (uint32_t)kv.first; x.n = kv.second.n; x.np = (uint16_t)kv.second.pay.size(); x.imin = kv.second.imin; FOUT.push_back(x); }
    FMAP.clear(); std::sort(FOUT.begin(), FOUT.end(), [](const F& a, const F& b) { return a.s != b.s ? a.s < b.s : a.mint < b.mint; });
    fwrite(OUT.data(), sizeof(R), OUT.size(), ft); nt += OUT.size(); OUT.clear();
    fwrite(FOUT.data(), sizeof(F), FOUT.size(), ff); nf += FOUT.size(); FOUT.clear();
  }
  fclose(ft); fclose(ff);
  FILE* fk = fopen((out + ".keys.bin").c_str(), "wb"); fwrite(KTAB.data(), 8, KTAB.size(), fk); fclose(fk);
  while (KFULL.size() < KTAB.size()) KFULL.push_back(Key(32, 0));
  FILE* f32 = fopen((out + ".keys32.bin").c_str(), "wb"); for (auto& k : KFULL) fwrite(k.data(), 1, 32, f32); fclose(f32);
  printf("%s files %zu dropped %d lines %llu bad %llu failed %llu rows %llu failrows %llu keys %zu pool_nomint %llu sizeofR %zu sizeofF %zu\n", argv[1], files.size(), nbadf,
         (unsigned long long)NL, (unsigned long long)NBAD, (unsigned long long)NFAIL, (unsigned long long)nt, (unsigned long long)nf, KTAB.size(), (unsigned long long)NTRUNC, sizeof(R), sizeof(F));
  return 0;
}
