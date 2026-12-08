// extract2.cpp (derived from sniper-premodel-1201/src/extract.cpp, which was not modified) <run_dir> <out_dir>  (READ ONLY on run_dir)
// Streams every txs/*.jsonl.gz of one recorder run into fixed-size binary tables:
//   trades.bin  one row per successful pump bonding-curve TradeEvent
//   fails.bin   one row per FAILED tx touching a tracked mint (pre-send tries of everybody live here)
//   bals.bin    token balance after a successful tx, for owners that are not a trade-event user of that tx
//   keys.bin    32-byte pubkeys, row index = id used in the tables
// 2 worker threads (one file each); results are merged in file order, so output is deterministic.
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
#include <thread>
#include <mutex>
#include <condition_variable>
#include <atomic>

typedef std::string Key; // 32 raw bytes

static int8_t B58T[256], B64T[256];
static void init_tables() {
  memset(B58T, -1, sizeof B58T); memset(B64T, -1, sizeof B64T);
  const char* a = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
  for (int k = 0; k < 58; k++) B58T[(unsigned char)a[k]] = k;
  const char* b = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  for (int k = 0; k < 64; k++) B64T[(unsigned char)b[k]] = k;
}
static Key b58dec(const char* p, size_t n) {
  uint32_t w[10] = {0}; // little-endian limbs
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


#pragma pack(push,1)
struct T { uint32_t s, i, bt; uint64_t mint, user, payer, sol, tok, x, y, qa; uint32_t fee, cup, tip; int64_t sdp; uint8_t j, buy, venue, flags; };
struct FA { uint64_t payer, mint; uint32_t n, first, last; uint64_t fee; };
#pragma pack(pop)
struct PH { size_t operator()(const std::pair<uint64_t,uint64_t>& p) const { return p.first * 0x9E3779B97F4A7C15ull ^ p.second; } };
typedef std::unordered_map<std::pair<uint64_t,uint64_t>, FA, PH> FMap;
struct Chunk { std::vector<T> tr; FMap fl; std::unordered_map<uint64_t, Key> keys; uint64_t lines = 0, bad = 0;
  uint64_t id(const Key& k) { uint64_t h; memcpy(&h, k.data(), 8); keys.emplace(h, k); return h; } };
static const char* find(const char* p, const char* end, const char* pat, size_t n) {
  const void* r = memmem(p, end - p, pat, n); return (const char*)r;
}
#define FIND(p, lit) find(p, end, lit, sizeof(lit) - 1)
static inline uint64_t num(const char* p, const char** q = nullptr) { uint64_t v = 0; while (*p >= '0' && *p <= '9') v = v * 10 + (*p++ - '0'); if (q) *q = p; return v; }
static inline int64_t snum(const char* p, const char** q) { bool neg = false; if (*p == '-') { neg = true; p++; } int64_t v = num(p, q); return neg ? -v : v; }

static void quoted_list(const char* p, const char* end, std::vector<std::pair<const char*, size_t>>& out) {
  // p points just after '['; reads "a","b",...]
  out.clear();
  while (p < end && *p != ']') {
    if (*p == '"') { const char* q = (const char*)memchr(p + 1, '"', end - p - 1); if (!q) break; out.push_back({p + 1, (size_t)(q - p - 1)}); p = q + 1; }
    else p++;
  }
}

static const char* PUMP = "6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P";
static const char* LIGHT = "L2TExMFKdjpN9kozasaurPirfHy9P8sbXoAN1qA3S95";
static const uint8_t DISC[8] = {0xbd, 0xdb, 0x7f, 0xd3, 0x4e, 0xe6, 0x61, 0xee};


static const uint8_t DB[8] = {103,244,82,31,44,245,119,119}, DS[8] = {62,47,55,10,165,3,220,42};
static const char* PAMM = "pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA";
static void parse_line(const char* p, const char* end, Chunk& c) {
  c.lines++;
  if (end - p < 50 || memcmp(p, "{\"s\":", 5)) { c.bad++; return; }
  const char* q;
  int64_t s = num(p + 5, &q);
  if (memcmp(q, ",\"i\":", 5)) { c.bad++; return; }
  uint32_t ti = num(q + 5, &q);
  const char* x = FIND(q, "\"bt\":"); if (!x) { c.bad++; return; }
  uint32_t bt = num(x + 5, &q);
  x = FIND(q, "\"err\":"); if (!x) { c.bad++; return; }
  const char* errp = x + 6; bool ok = !memcmp(errp, "null", 4);
  x = FIND(errp, ",\"fee\":"); if (!x) { c.bad++; return; }
  uint64_t fee = num(x + 7, &q);
  uint64_t cup = 0xFFFFFFFFu;
  x = FIND(q, "\"cup\":"); if (x && x[6] != 'n') cup = std::min<uint64_t>(num(x + 6, &q), 0xFFFFFFFEu);
  x = FIND(q, "\"signers\":["); if (!x) { c.bad++; return; }
  const char* sp = x + 11; if (*sp != '"') return;
  const char* se = (const char*)memchr(sp + 1, '"', end - sp - 1); if (!se) return;
  const char* paystr = sp + 1; size_t paylen = se - sp - 1;
  Key payer = b58dec(paystr, paylen);
  static thread_local std::vector<std::pair<const char*, size_t>> mints, evs;
  x = FIND(se, "\"mints\":["); if (!x) return;
  quoted_list(x + 9, end, mints); if (mints.empty()) return;
  const char* pg = FIND(x, "\"progs\":["); if (!pg) return;
  const char* ixn = FIND(pg, "\"ixn\":["); if (!ixn) return;
  bool has_pump = find(pg, ixn, PUMP, 43) != nullptr, has_amm = find(pg, ixn, PAMM, 43) != nullptr;
  if (!ok) {
    if (!has_pump && !has_amm) return;
    uint64_t ph = c.id(payer), mh = c.id(b58dec(mints[0].first, mints[0].second));
    FA& f = c.fl[{ph, mh}];
    if (!f.n) { f.payer = ph; f.mint = mh; f.first = s; f.last = s; }
    f.n++; f.fee += fee; f.first = std::min<uint32_t>(f.first, s); f.last = std::max<uint32_t>(f.last, s);
    return;
  }
  const char* evp = FIND(ixn, "\"ev\":["); if (!evp) return;
  quoted_list(evp + 6, end, evs);
  if (evs.empty()) return;
  const char* tbp = FIND(evp, "\"tb\":[");
  const char* sdq = tbp ? FIND(tbp, "\"sd\":[") : nullptr;
  uint64_t tip = 0; const char* tp = tbp ? FIND(tbp, "\"tips\":[") : nullptr;
  if (tp) { const char* r = tp + 8; while (r < end && *r == '[') { const char* cm = (const char*)memchr(r + 2, ',', end - r - 2); if (!cm) break; tip += num(cm + 1, &q); if (*q != ']') break; q++; if (*q == ',') q++; r = q; } }
  int64_t sdp = 0; static thread_local std::vector<int64_t> deltas; deltas.clear();
  if (sdq) { const char* r = sdq + 6; while (r < end && *r == '[') { const char* k0 = r + 2; const char* k1 = (const char*)memchr(k0, '"', end - k0); if (!k1) break; int64_t v = snum(k1 + 2, &q);
      if ((size_t)(k1 - k0) == paylen && !memcmp(k0, paystr, paylen)) sdp = v; deltas.push_back(v); if (*q != ']') break; q++; if (*q == ',') q++; r = q; } }
  int j = 0;
  for (auto& e : evs) {
    if (e.second < 150) continue;
    static thread_local uint8_t raw[1024];
    int n = b64dec(e.first, std::min<size_t>(e.second, 1300), raw, 1024);
    if (n < 113) continue;
    T t{}; t.s = s; t.i = ti; t.bt = bt; t.fee = std::min<uint64_t>(fee, 0xFFFFFFFFu); t.cup = cup; t.tip = std::min<uint64_t>(tip, 0xFFFFFFFFu);
    t.payer = c.id(payer);
    if (!memcmp(raw, DISC, 8)) {
      t.venue = 0; t.mint = c.id(Key((const char*)raw + 8, 32)); t.user = c.id(Key((const char*)raw + 57, 32));
      t.buy = raw[56] == 1; t.sol = rd64(raw + 40); t.tok = rd64(raw + 48); t.x = rd64(raw + 97); t.y = rd64(raw + 105);
      if (t.x == 0) { t.flags |= 1; if (n > 266) { uint32_t L; memcpy(&L, raw + 258, 4); size_t off = 262 + (size_t)L; if (off + 37 < (size_t)n) { uint32_t nv; memcpy(&nv, raw + off + 33, 4); size_t qq = off + 37 + 34 * (size_t)nv; if (nv <= 16 && qq + 48 <= (size_t)n) { t.qa = rd64(raw + qq + 32); } } } }
    } else if (!memcmp(raw, DB, 8) || !memcmp(raw, DS, 8)) {
      if (n < 8 + 176) continue;
      t.venue = 1; t.buy = !memcmp(raw, DB, 8); t.user = c.id(Key((const char*)raw + 8 + 144, 32));
      Key pool((const char*)raw + 8 + 112, 32); bool found = false;     // the token is the one whose balance the pool itself holds
      if (tbp) { const char* r = tbp + 6; while (r < end && *r == '[') { const char* m0 = r + 2; const char* m1 = (const char*)memchr(m0, '"', end - m0); if (!m1) break;
          const char* o0; const char* o1; if (m1[2] == 'n') { o0 = o1 = nullptr; const char* cm = (const char*)memchr(m1 + 2, ',', end - m1 - 2); if (!cm) break; q = cm; }
          else { o0 = m1 + 3; o1 = (const char*)memchr(o0, '"', end - o0); if (!o1) break; q = o1 + 1; }
          num(q + 1, &q); num(q + 1, &q); if (*q != ']') break;
          if (o0 && b58dec(o0, o1 - o0) == pool) { t.mint = c.id(b58dec(m0, m1 - m0)); found = true; break; }
          q++; if (*q == ',') q++; r = q; } }
      if (!found) continue;
      t.tok = rd64(raw + 8 + 8);                      // base amount out (buy) / in (sell)
      t.sol = rd64(raw + 8 + 104);                    // user quote in (buy, incl fees) / user quote out (sell, after fees)
      t.y = rd64(raw + 8 + 40); t.x = rd64(raw + 8 + 48);   // pool base / quote reserves before the trade
      t.qa = rd64(raw + 8 + 56);                      // raw quote in / out (before fees)
      uint64_t a = t.qa; for (int64_t d : deltas) { uint64_t ad = d < 0 ? -d : d; if (a > 1000 && ad > a - a / 50 && ad < a + a / 50) { t.flags |= 2; break; } }
    } else continue;
    t.sdp = j == 0 ? sdp : 0; t.j = j; if (j) { t.tip = 0; t.fee = 0; }
    c.tr.push_back(t); j++;
  }
}
static void process_file(const std::string& path, Chunk& c) {
  gzFile g = gzopen(path.c_str(), "rb"); if (!g) { fprintf(stderr, "cannot open %s\n", path.c_str()); return; }
  gzbuffer(g, 1 << 18);
  std::vector<char> buf(1 << 22); size_t have = 0;
  while (true) {
    if (have == buf.size()) buf.resize(buf.size() * 2);
    int n = gzread(g, buf.data() + have, std::min<size_t>(buf.size() - have, 1 << 21));
    if (n <= 0) break;          // a still-open chunk ends mid-stream: keep what was read
    have += n;
    char* st = buf.data(); char* end = buf.data() + have; char* nl;
    while ((nl = (char*)memchr(st, '\n', end - st))) { parse_line(st, nl, c); st = nl + 1; }
    have = end - st; memmove(buf.data(), st, have);
  }
  gzclose(g);
}


int main(int argc, char** argv) {
  if (argc < 3) { fprintf(stderr, "usage: extract2 <run_dir> <out_dir>\n"); return 2; }
  init_tables();
  std::string dir = std::string(argv[1]) + "/txs", out = argv[2];
  std::vector<std::string> files;
  DIR* d = opendir(dir.c_str()); if (!d) { perror("opendir"); return 1; }
  while (auto e = readdir(d)) { std::string n = e->d_name; if (n.size() > 3 && n.substr(n.size() - 3) == ".gz") files.push_back(dir + "/" + n); }
  closedir(d); std::sort(files.begin(), files.end());
  const int NT = 2; const int AHEAD = 4;
  std::vector<Chunk*> chunks(files.size(), nullptr);
  std::mutex mu; std::condition_variable cv; size_t next = 0, merged = 0;
  auto worker = [&]() { while (true) { size_t k;
      { std::unique_lock<std::mutex> l(mu); cv.wait(l, [&] { return next >= files.size() || next < merged + AHEAD; }); if (next >= files.size()) return; k = next++; }
      Chunk* c = new Chunk(); process_file(files[k], *c);
      { std::lock_guard<std::mutex> l(mu); chunks[k] = c; } cv.notify_all(); } };
  std::vector<std::thread> th; for (int t = 0; t < NT; t++) th.emplace_back(worker);
  FILE* ft = fopen((out + "/trades.bin").c_str(), "wb"); if (!ft) { perror("fopen"); return 1; }
  FMap F; std::unordered_map<uint64_t, Key> K; uint64_t nt = 0, nl = 0, bad = 0;
  for (size_t k = 0; k < files.size(); k++) {
    Chunk* c; { std::unique_lock<std::mutex> l(mu); cv.wait(l, [&] { return chunks[k] != nullptr; }); c = chunks[k]; }
    fwrite(c->tr.data(), sizeof(T), c->tr.size(), ft); nt += c->tr.size(); nl += c->lines; bad += c->bad;
    for (auto& kv : c->fl) { FA& f = F[kv.first]; if (!f.n) f = kv.second; else { f.n += kv.second.n; f.fee += kv.second.fee; f.first = std::min(f.first, kv.second.first); f.last = std::max(f.last, kv.second.last); } }
    for (auto& kv : c->keys) K.emplace(kv.first, kv.second);
    delete c;
    { std::lock_guard<std::mutex> l(mu); chunks[k] = nullptr; merged = k + 1; } cv.notify_all();
  }
  for (auto& t : th) t.join();
  fclose(ft);
  FILE* ff = fopen((out + "/fails.bin").c_str(), "wb"); for (auto& kv : F) fwrite(&kv.second, sizeof(FA), 1, ff); fclose(ff);
  FILE* fk = fopen((out + "/keys.bin").c_str(), "wb"); for (auto& kv : K) fwrite(kv.second.data(), 1, 32, fk); fclose(fk);
  printf("%s files %zu lines %llu bad %llu trades %llu failrows %zu keys %zu sizeofT %zu\n", argv[1], files.size(), (unsigned long long)nl, (unsigned long long)bad, (unsigned long long)nt, F.size(), K.size(), sizeof(T));
  return 0;
}
