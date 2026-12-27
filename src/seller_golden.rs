// =====================================================================================================================
// dip100 SELLER (sl1): THE GOLDEN FILES (tests and tools only). Agent YOUNG wrote them with the study's own code:
// /data/tapes/program-1224/onearm/young/golden/{state,stream,rows,model} = the state at the end of one slot, the events after it, and for every
// coin, slot and named holder the 143 inputs and the score. The files are not in the repo.
// =====================================================================================================================
use super::*;

pub const DIR: &str = "/data/tapes/program-1224/onearm/young/golden";
/// one event of the stream: a create (kind 0) or a trade event, in chain order
#[derive(Clone, Copy, Debug)]
pub struct Ev { pub slot: u32, pub idx: u32, pub j: u8, pub kind: u8, pub mint: Pk, pub user: Pk, pub sol: u64, pub tok: u64, pub vsol: u64, pub vtok: u64, pub fee: u32, pub mayhem: bool }
#[derive(Clone, Copy, Debug)]
pub struct GRow { pub mint: Pk, pub slot: u32, pub rank: u8, pub holder: u64, pub bag: f64, pub p: f32, pub v: f32, pub score: f32 }

struct Rd<'a>(&'a [u8]);
impl Rd<'_> {
    fn n<const N: usize>(&mut self) -> [u8; N] { let r = self.0[..N].try_into().unwrap(); self.0 = &self.0[N..]; r }
    fn u32(&mut self) -> u32 { u32::from_le_bytes(self.n()) }
    fn u64(&mut self) -> u64 { u64::from_le_bytes(self.n()) }
    fn f32(&mut self) -> f32 { f32::from_le_bytes(self.n()) }
    fn f64(&mut self) -> f64 { f64::from_le_bytes(self.n()) }
    fn a32<const N: usize>(&mut self) -> [f32; N] { std::array::from_fn(|_| self.f32()) }
}
fn file(d: &str, p: &str, rec: usize) -> std::io::Result<Vec<u8>> {
    let b = std::fs::read(format!("{d}/{p}"))?;
    if rec > 0 && b.len() % rec != 0 { return Err(std::io::Error::other(format!("{d}/{p}: {} bytes are no whole number of {rec}-byte records", b.len()))); }
    Ok(b)
}
/// the slots of the slice: the state is the end of the first, the rows end with the second
pub fn slice(d: &str) -> std::io::Result<(u32, u32)> {
    let s = String::from_utf8_lossy(&file(d, "state/slice.txt", 0)?).to_string();
    let mut i = s.split_whitespace().filter_map(|x| x.parse().ok());
    Ok((i.next().unwrap(), i.next().unwrap()))
}
pub fn events(d: &str) -> std::io::Result<Vec<Ev>> {
    Ok(file(d, "stream/events.bin", 112)?.chunks_exact(112).map(|b| {
        let mut r = Rd(b);
        Ev { slot: r.u32(), idx: u16::from_le_bytes(r.n()) as u32, j: r.n::<1>()[0], kind: r.n::<1>()[0], mint: r.n(), user: r.n(), sol: r.u64(), tok: r.u64(), vsol: r.u64(), vtok: r.u64(), fee: r.u32(), mayhem: r.n::<1>()[0] != 0 }
    }).collect())
}
pub fn rows(d: &str) -> std::io::Result<(Vec<GRow>, Vec<[f32; NF]>)> {
    let g: Vec<GRow> = file(d, "rows/rows.bin", 68)?.chunks_exact(68).map(|b| {
        let mut r = Rd(b);
        let (mint, slot, rank) = (r.n(), r.u32(), r.n::<4>()[0]);
        GRow { mint, slot, rank, holder: r.u64(), bag: r.f64(), p: r.f32(), v: r.f32(), score: r.f32() }
    }).collect();
    let x: Vec<[f32; NF]> = file(d, "rows/inputs.f32", NF * 4)?.chunks_exact(NF * 4).map(|b| Rd(b).a32()).collect();
    assert_eq!(g.len(), x.len());
    Ok((g, x))
}
/// the engine's state at the end of the slice's first slot
pub fn core(d: &str, model: Option<Model>) -> std::io::Result<Core> {
    let (t0, _) = slice(d)?;
    let wb = file(d, "state/wallets.bin", 104)?;
    let mut w = Wallets::new(wb.len() / 104 + 100_000);
    for b in wb.chunks_exact(104) {
        let mut r = Rd(b);
        let (k, _, f) = (r.u64(), r.u32(), r.a32::<23>());
        assert_eq!(f[1], f[21], "nfr is always nsold");
        let g = w.id(k);
        *w.mt(g) = Ws::from_arr(&std::array::from_fn(|i| if i < 21 { f[i] } else { f[22] }));
    }
    drop(wb);
    let own: Vec<Pk> = String::from_utf8_lossy(&file(d, "state/own_wallets.txt", 0)?).lines().filter_map(|l| l.split_whitespace().next().map(crate::tx::pk)).collect();
    let mut c = Core::new(model, w, &own, true);
    c.clock = t0;
    let hb = file(d, "state/holders.bin", 52)?;
    let mut hr = hb.chunks_exact(52);
    let mut ids = FxHashMap::default();
    const CR: usize = 32 + 8 + 4 * 11 + 8 * 5 + 4 * 2 + 32 * 4 * 6 + 32 * 2 * 3 + 4;
    for b in file(d, "state/coins.bin", CR)?.chunks_exact(CR) {
        let mut r = Rd(b);
        let (mint, creator, id) = (r.n::<32>(), r.u64(), r.u32());
        let creg = c.w.id(creator);
        let u: [u32; 10] = std::array::from_fn(|_| r.u32());
        let v: [f64; 5] = std::array::from_fn(|_| r.f64());
        let (sb1, lds) = (r.f32(), r.f32());
        let rs: [u32; 32] = std::array::from_fn(|_| r.u32());
        let (rv, rb, rsl, rq, rmax) = (r.a32(), r.a32(), r.a32(), r.a32(), r.a32());
        let mut u16s = || -> [u16; 32] { std::array::from_fn(|_| u16::from_le_bytes(r.n())) };
        let (rnb, rns, rnw) = (u16s(), u16s(), u16s());
        let nh = r.u32();
        let act = u[1] != 0;
        let (mut h, mut hx, mut keys) = (Vec::new(), FxHashMap::default(), Vec::new());
        for _ in 0..nh {
            let mut q = Rd(hr.next().expect("holders.bin ends early"));
            let k = q.u64();
            let f: [f64; 4] = std::array::from_fn(|_| q.f64());
            let (fs, lb, e) = (q.u32(), q.u32(), q.n::<4>());
            let g = c.w.id(k);
            hx.insert(g, h.len() as u32);
            h.push(Hd { g, fs, lb, bun: e[0] != 0, cre: e[1] != 0, sold: e[2] != 0, tok: f[0], btok: f[1], cost: f[2], real: f[3] });
            // (the files have 8 bytes of a holder's address: enough for the records, not for a real check on chain)
            let mut pk = [0u8; 32]; pk[..8].copy_from_slice(&k.to_le_bytes());
            keys.push(pk);
        }
        // the trades before the slice are not in the files: one stands for them (the curve they left)
        let a = vec![Tx { s: u[2].min(t0), i: 0, g: 0, fee: 0, own: false, va: v[0], ds: 0.0, dt: 0.0 }];
        let co = Coin { mint, cs: u[0], act, creg, v: v[0], lt: u[2], pk: v[1], pks: u[3], rs, rv, rb, rsl, rq, rmax, rnb, rns, rnw, nbt: u[6] as i32, nst: u[7] as i32, h, hx, nd: u[4] as i32, sb1, nb1: u[9] as i32, ld: u[5], lds,
            ldv: v[2], bun0: v[3], nbun: u[8] as i32, cresold: v[4], a, keys, broken: false, stop: 0 };
        let n = c.coins.len() as u32;
        ids.insert(id, n); c.by.insert(mint, n); c.by8.insert(id8(&mint), n);
        c.coins.push(Some(Box::new(co)));
        if act { c.act.push(n); } else { c.stop_coin(n, t0); }
    }
    assert!(hr.next().is_none(), "holders.bin is longer than its coins say");
    for b in file(d, "state/pending.bin", 40)?.chunks_exact(40) {
        let mut r = Rd(b);
        let (due, ty, coin, k, v, a, b1, dd) = (r.u32(), r.n::<4>()[0], r.u32(), r.u64(), r.f64(), r.f32(), r.f32(), r.f32());
        let (g, co) = (c.w.id(k), ids[&coin]);
        if ty == 6 { c.known6.push((due, g, [dd, a, b1], v)); } else { c.ring[due as usize & (RINGN - 1)].push(Pend { ty, c: co, g, v }); }
    }
    Ok(c)
}
/// the events of one tx and coin become one `Row` (the live adapter does the same: seller::rows_of)
pub fn feed(c: &mut Core, e: &[Ev], i: &mut usize, upto: u32) {
    while *i < e.len() && e[*i].slot <= upto {
        let z = *i;
        while *i < e.len() && (e[*i].slot, e[*i].idx) == (e[z].slot, e[z].idx) { *i += 1; }
        let tx = &e[z..*i];
        for x in tx.iter().filter(|x| x.kind == 0) { c.create(&x.mint, x.slot, &x.user, x.mayhem); }
        rows_of(tx[0].slot, tx[0].idx, tx[0].fee, tx.iter().filter(|x| x.kind != 0).map(|x| T1 { mint: x.mint, user: x.user, sol: x.sol, tok: x.tok, vsol: x.vsol, vtok: x.vtok, buy: x.kind == 1 }), &mut |r| c.trade(&r));
    }
}
/// what the comparison found
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cmp { pub rows: usize, pub golden: usize, pub missing: usize, pub extra: usize, pub other_holder: usize, pub other_bag: usize, pub same: usize, pub off: usize, pub worst_input: f64, pub score_same: usize, pub score_off: usize, pub worst_score: f64, pub arm: usize, pub arm_other: usize }
pub const THR: f32 = 1.89e-4;
/// rows made here (named holders + inputs) against the golden ones: inputs within 1e-4 relative, score within 1e-5
pub fn compare(d: &str, named: &[Named], x: &[[f32; NF]]) -> std::io::Result<Cmp> {
    let (g, gx) = rows(d)?;
    let mut by: FxHashMap<(Pk, u32, u8), usize> = g.iter().enumerate().map(|(i, r)| ((r.mint, r.slot, r.rank), i)).collect();
    let mut r = Cmp { rows: named.len(), golden: g.len(), ..Default::default() };
    for (n, a) in named.iter().zip(x) {
        let Some(i) = by.remove(&(n.mint, n.slot, n.rank)) else { r.extra += 1; continue };
        let (q, b) = (&g[i], &gx[i]);
        if q.holder != n.holder { r.other_holder += 1; }
        // (the golden file writes the bag with 7 digits)
        if (q.bag - n.bag).abs() > n.bag * 1e-6 { r.other_bag += 1; }
        let mut w = 0f64;
        for (p, q) in a.iter().zip(b) {
            if p == q || (p.is_nan() && q.is_nan()) { continue; }
            w = w.max(if p.is_nan() || q.is_nan() { f64::INFINITY } else { (*p as f64 - *q as f64).abs() / (q.abs() as f64).max(1e-12) });
        }
        if w == 0.0 { r.same += 1; }
        if w > 1e-4 { r.off += 1; }
        r.worst_input = r.worst_input.max(w);
        let ds = (n.ev() as f64 - q.score as f64).abs();
        if n.ev() == q.score { r.score_same += 1; }
        if ds > 1e-5 { r.score_off += 1; }
        r.worst_score = r.worst_score.max(ds);
        let (y, z) = (n.ev() > THR, q.score > THR);
        r.arm += z as usize; r.arm_other += (y != z) as usize;
    }
    r.missing = by.len();
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// agent YOUNG's golden slice (20 busy minutes of 24 Dec): every input and score bit for bit. The files are not in the repo: without them it says so
    #[test]
    fn sl1_young_golden_slice() {
        let (m, d) = (std::env::var("SL1_MODEL_Y").unwrap_or("/home/it/sniper-data/dip100-seller/young_norec.sl1m".into()), DIR);
        if !std::path::Path::new(&m).exists() || !std::path::Path::new(d).exists() { eprintln!("SKIPPED: no golden files here ({m}, {d})"); return; }
        let model = Model::load(&m, Some(crate::seller_model::SHA256), &input_names()).unwrap();
        let (t0, t1) = slice(d).unwrap();
        let (mut c, e) = (core(d, Some(model)).unwrap(), events(d).unwrap());
        c.keep_x = Some(Vec::new());
        let (mut i, mut out) = (0, Vec::new());
        while i < e.len() && e[i].slot <= t0 { i += 1; }
        for s in t0 + 1..=t1 { feed(&mut c, &e, &mut i, s); c.close(s, &mut out); }
        let x = c.keep_x.take().unwrap();
        let r = compare(d, &out, &x).unwrap();
        eprintln!("{r:?}");
        assert!(r.golden == 41_631 && r.same == r.golden && r.score_same == r.golden && r.missing + r.extra + r.other_holder + r.other_bag + r.arm_other == 0 && r.arm == 610, "{r:?}");
    }
}
