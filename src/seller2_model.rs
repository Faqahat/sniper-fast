// =====================================================================================================================
// dip111 SELLER2 (sl2): THE SECOND SCORE'S MODEL FILE, the pure part. The study's daily fit (LightGBM trees on 8-bit bins, exported by its own expf.py
// as <run>.mod, with the stored bin edges edges.f32) packed into ONE flat file, SL2M, by `sl2_replay pack`: what a refit or a better model of the same
// 156 inputs changes is this file only. How many outputs, trees and nodes there are is read from it; which output is the chance and which the money is
// named in the TABLE file (src/seller2_pick.rs). The engine refuses another sha256 than the control file's, an input it does not know or another order. A model may
// use FEWER inputs than the engine makes (one taught without the 13 of others' tries): its head names only those, in the engine's order.
//   b"SL2M\x01\0\0\0", u32 length of the JSON head, the head {name, names[156], edges, models [{name, kind, base, trees, nodes}], train, source}, the edges
//   (inputs x edges f32), then per model, trees x nodes each: feature i16, left i16, right i16, cut u8, value f32. Little endian. base = the f32's bits.
// THE WALK is the study's (yxf.cpp `Mod::ev`): bin = how many edges lie under the value (no number: 255); feature < 0 = a leaf; bin <= cut goes left; the sum in f32,
// tree after tree; kind "logistic": 1 / (1 + e^-sum) in f32.
// =====================================================================================================================
use sha2::Digest;

pub const MAGIC: [u8; 8] = *b"SL2M\x01\0\0\0";
/// more than any file ever needs: outputs / trees of one / nodes of a tree
const MAX: [usize; 3] = [64, 20_000, 8_192];

#[derive(Clone, Copy, Debug)]
#[repr(C)]
struct Node { v: f32, f: u16, l: u16, r: u16, b: u8, leaf: u8 }
#[derive(Clone, Debug)]
pub struct Out { pub name: String, pub logistic: bool, pub base: f32, pub trees: usize, pub nodes: usize, /// no row can get more (the largest leaf of every tree; logistic: 1)
    pub hi: f32, n: Vec<Node> }
/// rows walked side by side
const SIDE: usize = 8;
impl Out {
    /// `eval` of every row of `x` that `who` names, SIDE of them side by side through each tree (a leaf leads to itself): the same sums in the same order, bit for bit,
    /// in a third of the time
    pub fn eval_many(&self, x: &[[u8; super::NF2]], who: &[u32], o: &mut Vec<f32>) {
        o.clear();
        for w in who.chunks(SIDE) {
            let mut s = [self.base; SIDE];
            for t in self.n.chunks_exact(self.nodes) {
                let mut i = [0u16; SIDE];
                loop {
                    let mut open = 0u8;
                    for (i, w) in i.iter_mut().zip(w) { let n = &t[*i as usize]; *i = if x[*w as usize][n.f as usize] <= n.b { n.l } else { n.r }; open |= 1 ^ n.leaf; }
                    if open == 0 { break; }
                }
                for (s, i) in s.iter_mut().zip(&i).take(w.len()) { *s += t[*i as usize].v; }
            }
            o.extend(s[..w.len()].iter().map(|s| if self.logistic { 1.0 / (1.0 + (-*s).exp()) } else { *s }));
        }
    }
    #[inline]
    pub fn eval(&self, x: &[u8]) -> f32 {
        let mut s = self.base;
        for t in self.n.chunks_exact(self.nodes) {
            let mut i = 0usize;
            loop {
                let n = &t[i];
                if n.leaf != 0 { s += n.v; break; }
                i = if x[n.f as usize] <= n.b { n.l } else { n.r } as usize;
            }
        }
        if self.logistic { 1.0 / (1.0 + (-s).exp()) } else { s }
    }
}
#[derive(Clone, Debug)]
pub struct Model2 { pub name: String, pub sha256: String, pub head: serde_json::Value, /// where in the engine's row each of the file's inputs stands
    pub at: Vec<usize>, pub edges: usize, e: Vec<f32>, pub outs: Vec<Out> }

pub fn sha_hex(b: &[u8]) -> String { sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
fn f32s(b: &[u8]) -> Vec<f32> { b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect() }
/// one model's arrays (the same bytes in <run>.mod and in SL2M)
pub(crate) fn arrays(b: &[u8], name: &str, logistic: bool, base: f32, t: usize, k: usize, nf: usize) -> Result<Out, String> {
    let c = t * k;
    let i2 = |o: usize, i: usize| i16::from_le_bytes([b[o + 2 * i], b[o + 2 * i + 1]]);
    let mut n = Vec::with_capacity(c);
    for i in 0..c {
        let (f, l, r) = (i2(0, i), i2(2 * c, i), i2(4 * c, i));
        let v = f32::from_le_bytes(b[7 * c + 4 * i..7 * c + 4 * i + 4].try_into().unwrap());
        let leaf = f < 0;
        if !leaf && (f as usize >= nf || l < 0 || r < 0 || l as usize >= k || r as usize >= k || l as usize <= i % k || r as usize <= i % k) { return Err(format!("{name}: tree {} node {}: bad split", i / k, i % k)); }
        if leaf && !v.is_finite() { return Err(format!("{name}: tree {} node {}: no number", i / k, i % k)); }
        let me = (i % k) as u16;
        n.push(if leaf { Node { v, f: 0, l: me, r: me, b: 0, leaf: 1 } } else { Node { v, f: f as u16, l: l as u16, r: r as u16, b: b[6 * c + i], leaf: 0 } });
    }
    // (a tree's unused places hold a leaf of value 0 or none at all: they only make the bound wider)
    let hi = if logistic { 1.0 } else { base + n.chunks_exact(k).map(|t| t.iter().filter(|n| n.leaf != 0).fold(f32::NEG_INFINITY, |a, n| a.max(n.v)) as f64).sum::<f64>() as f32 + 1e-3 };
    Ok(Out { name: name.into(), logistic, base, trees: t, nodes: k, hi, n })
}
fn sizes(name: &str, t: usize, k: usize) -> Result<usize, String> { if t == 0 || k == 0 || t > MAX[1] || k > MAX[2] { return Err(format!("{name}: {t} trees of {k} nodes")); } Ok(t * k * 11) }

/// the study's two files -> an SL2M file's bytes. `names`: the inputs in order; `outs`: the outputs' names in the file's order; `more`: what else the head carries
pub fn pack(edges: &[u8], md: &[u8], names: &[String], outs: &[String], more: serde_json::Value) -> Result<Vec<u8>, String> {
    let nf = names.len();
    if nf == 0 || edges.len() % (4 * nf) != 0 { return Err(format!("{} bytes of edges for {nf} inputs", edges.len())); }
    let mut o = 0usize;
    let mut take = |n: usize| -> Result<&[u8], String> { let s = md.get(o..o + n).ok_or("the .mod file ends too early")?; o += n; Ok(s) };
    let i4 = |b: &[u8]| i32::from_le_bytes(b.try_into().unwrap());
    let n = i4(take(4)?);
    if n <= 0 || n as usize != outs.len() { return Err(format!("{n} models, {} output names", outs.len())); }
    let (mut hs, mut body) = (Vec::new(), Vec::new());
    for name in outs {
        let (lg, t, k) = (i4(take(4)?), i4(take(4)?), i4(take(4)?));
        let b0 = f32::from_le_bytes(take(4)?.try_into().unwrap());
        if !(0..=1).contains(&lg) || t <= 0 || k <= 0 { return Err(format!("{name}: kind {lg}, {t} trees, {k} nodes")); }
        body.extend_from_slice(take(sizes(name, t as usize, k as usize)?)?);
        hs.push(serde_json::json!({"name": name, "kind": if lg == 1 { "logistic" } else { "sum" }, "base": b0.to_bits(), "trees": t, "nodes": k}));
    }
    if o != md.len() { return Err(format!("{} bytes left over in the .mod file", md.len() - o)); }
    let mut h = serde_json::json!({"names": names, "edges": edges.len() / 4 / nf, "models": hs, "source": {"mod_sha256": sha_hex(md), "edges_sha256": sha_hex(edges)}});
    if let Some(m) = more.as_object() { for (k, v) in m { h[k] = v.clone(); } }
    let h = serde_json::to_vec(&h).map_err(|e| e.to_string())?;
    let mut b = MAGIC.to_vec();
    b.extend_from_slice(&(h.len() as u32).to_le_bytes()); b.extend_from_slice(&h); b.extend_from_slice(edges); b.extend_from_slice(&body);
    Ok(b)
}

impl Model2 {
    /// the file's bytes; `want`: the sha256 it must have (None: tools only); `inputs`: the names and the order its reader fills in (the file may leave some out)
    pub fn from_bytes(b: &[u8], want: Option<&str>, inputs: &[&str]) -> Result<Model2, String> {
        let sha = sha_hex(b);
        if let Some(w) = want { if !w.eq_ignore_ascii_case(&sha) { return Err(format!("sha256 {sha}, wanted {w}")); } }
        let mut o = 0usize;
        let mut take = |n: usize| -> Result<&[u8], String> { let s = b.get(o..o + n).ok_or("the file ends too early")?; o += n; Ok(s) };
        if take(8)? != MAGIC { return Err("not an SL2M file".into()); }
        let hl = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let h: serde_json::Value = serde_json::from_slice(take(hl)?).map_err(|e| format!("head: {e}"))?;
        let names: Vec<&str> = h["names"].as_array().ok_or("no names")?.iter().map(|x| x.as_str().unwrap_or("?")).collect();
        if names.is_empty() { return Err("no names".into()); }
        let mut at: Vec<usize> = Vec::with_capacity(names.len());
        for (i, a) in names.iter().enumerate() {
            let k = inputs.iter().position(|b| a == b).ok_or(format!("input {i} \"{a}\" is none of this engine's {}", inputs.len()))?;
            if at.last().is_some_and(|l| *l >= k) { return Err(format!("input {i} \"{a}\" stands in another order than the engine's")); }
            at.push(k);
        }
        let nf = names.len();
        let ne = h["edges"].as_u64().filter(|n| (1..=254).contains(n)).ok_or("the edges' number")? as usize;
        let e = f32s(take(nf * ne * 4)?);
        for (i, c) in e.chunks_exact(ne).enumerate() { if c.iter().any(|x| x.is_nan()) || c.windows(2).any(|w| w[0] > w[1]) { return Err(format!("input {i}: its edges do not rise")); } }
        let ms = h["models"].as_array().filter(|m| (1..=MAX[0]).contains(&m.len())).ok_or("no models")?;
        let mut outs: Vec<Out> = Vec::new();
        for m in ms {
            let name = m["name"].as_str().ok_or("a model without a name")?;
            if outs.iter().any(|x| x.name == name) { return Err(format!("two outputs \"{name}\"")); }
            let lg = match m["kind"].as_str() { Some("logistic") => true, Some("sum") => false, k => return Err(format!("{name}: kind {k:?}")) };
            let base = f32::from_bits(m["base"].as_u64().ok_or("no base")? as u32);
            if !base.is_finite() { return Err(format!("{name}: its base is no number")); }
            let (t, k) = (m["trees"].as_u64().unwrap_or(0) as usize, m["nodes"].as_u64().unwrap_or(0) as usize);
            outs.push(arrays(take(sizes(name, t, k)?)?, name, lg, base, t, k, nf)?);
        }
        if o != b.len() { return Err("bytes left over".into()); }
        Ok(Model2 { name: h["name"].as_str().unwrap_or("?").into(), sha256: sha, at, edges: ne, e, outs, head: h })
    }
    pub fn load(path: &str, want: Option<&str>, inputs: &[&str]) -> Result<Model2, String> { Model2::from_bytes(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?, want, inputs).map_err(|e| format!("{path}: {e}")) }
    /// does any of its trees ask for this input of the engine's row?
    pub fn uses(&self, i: usize) -> bool { self.at.iter().position(|a| *a == i).is_some_and(|k| self.outs.iter().any(|o| o.n.iter().any(|n| n.leaf == 0 && n.f as usize == k))) }
    /// how many of the inputs that come from others' tries it reads (0: the arm scores the same with a dead tries feed)
    pub fn tries_read(&self) -> usize { (super::FIRST_TRY..super::FIRST_TRY + super::NT).chain([super::NF2 - 1]).filter(|i| self.uses(*i)).count() }
    /// an output's number by its name
    pub fn out(&self, name: &str) -> Option<usize> { self.outs.iter().position(|o| o.name == name) }
    #[inline]
    pub fn bin(&self, i: usize, x: f32) -> u8 { if !x.is_finite() { return 255; } self.e[i * self.edges..(i + 1) * self.edges].partition_point(|e| *e < x) as u8 }
    /// the engine's row -> the file's bins (as many as the file has inputs)
    #[inline]
    pub fn bins(&self, x: &[f32], o: &mut [u8]) { for (i, (k, o)) in self.at.iter().zip(o.iter_mut()).enumerate() { *o = self.bin(i, x[*k]); } }
    pub fn trees(&self) -> usize { self.outs.iter().map(|o| o.trees).sum() }
    pub fn bytes(&self) -> usize { self.e.len() * 4 + self.outs.iter().map(|o| o.n.len() * std::mem::size_of::<Node>()).sum::<usize>() }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// two inputs with three edges; `p`: one tree of three nodes (input 0 at cut 1), `v`: two trees
    fn files() -> (Vec<u8>, Vec<u8>) {
        let e: Vec<u8> = [1.0f32, 2.0, 3.0, -1.0, 0.0, 1.0].iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut m = 2i32.to_le_bytes().to_vec();
        let mut put = |lg: i32, b0: f32, t: &[[(i16, i16, i16, u8, f32); 3]]| {
            m.extend(lg.to_le_bytes()); m.extend((t.len() as i32).to_le_bytes()); m.extend(3i32.to_le_bytes()); m.extend(b0.to_le_bytes());
            let a: Vec<_> = t.iter().flatten().collect();
            for x in &a { m.extend(x.0.to_le_bytes()); } for x in &a { m.extend(x.1.to_le_bytes()); } for x in &a { m.extend(x.2.to_le_bytes()); } for x in &a { m.push(x.3); } for x in &a { m.extend(x.4.to_le_bytes()); }
        };
        put(1, -1.0, &[[(0, 1, 2, 1, 0.0), (-1, 0, 0, 0, 2.0), (-1, 0, 0, 0, -2.0)]]);
        put(0, 0.5, &[[(1, 1, 2, 254, 0.0), (-1, 0, 0, 0, 0.25), (-1, 0, 0, 0, 8.0)], [(0, 1, 2, 0, 0.0), (-1, 0, 0, 0, 1.0), (-1, 0, 0, 0, 0.0)]]);
        (e, m)
    }
    fn s(x: &[&str]) -> Vec<String> { x.iter().map(|x| x.to_string()).collect() }
    fn file() -> Vec<u8> { let (e, m) = files(); pack(&e, &m, &s(&["a", "b"]), &s(&["p", "v"]), serde_json::json!({"name": "t", "train": ["x"]})).unwrap() }

    #[test]
    fn sl2_model_bins_and_walk() {
        let m = Model2::from_bytes(&file(), None, &["a", "b"]).unwrap();
        assert_eq!((m.name.as_str(), m.outs.len(), m.trees(), m.edges, m.out("v"), m.out("x")), ("t", 2, 3, 3, Some(1), None));
        // (an edge itself lies in the bin under it; no number: 255)
        assert_eq!([0.5, 1.0, 1.5, 3.0, 9.0, f32::NAN, f32::INFINITY].map(|x| m.bin(0, x)), [0, 0, 1, 2, 3, 255, 255]);
        let mut b = [0u8; 2];
        m.bins(&[1.5, 0.0], &mut b); assert_eq!(b, [1, 1]);
        assert_eq!((m.outs[0].eval(&b), m.outs[1].eval(&b)), (1.0 / (1.0 + (-1.0f32).exp()), 0.75));
        assert_eq!(m.outs[0].eval(&[2, 0]), 1.0 / (1.0 + 3.0f32.exp()));
        assert_eq!(m.outs[1].eval(&[0, 255]), 9.5);
    }
    /// rows side by side: the same bits as one by one, whatever their number and which of them are asked for; no row gets more than `hi`
    #[test]
    fn sl2_model_rows_side_by_side() {
        let m = Model2::from_bytes(&file(), None, &["a", "b"]).unwrap();
        let x: Vec<[u8; crate::seller::two::NF2]> = (0..41u32).map(|i| { let mut r = [0u8; crate::seller::two::NF2]; r[0] = (i * 7 % 4) as u8; r[1] = if i % 5 == 0 { 255 } else { (i * 3 % 4) as u8 }; r }).collect();
        let mut o = vec![9.0];
        for who in [vec![], vec![3], (0..8).collect::<Vec<u32>>(), (0..41).collect(), (0..41).filter(|i| i % 3 == 1).collect()] {
            for q in &m.outs { q.eval_many(&x, &who, &mut o); assert_eq!(o.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), who.iter().map(|i| q.eval(&x[*i as usize]).to_bits()).collect::<Vec<_>>()); assert!(o.iter().all(|v| *v <= q.hi)); }
        }
        assert!(m.outs[0].hi == 1.0 && m.outs[1].hi >= 9.5 && m.outs[1].hi < 9.6);
    }
    /// a model of fewer inputs than the engine's row: each is read where the engine has it
    #[test]
    fn sl2_model_with_fewer_inputs() {
        let m = Model2::from_bytes(&file(), None, &["x", "a", "y", "b", "z"]).unwrap();
        assert_eq!((m.at.clone(), m.uses(0), m.uses(3)), (vec![1, 3], false, true));
        let mut b = [0u8; 2];
        m.bins(&[9.0, 1.5, 9.0, 0.0, 9.0], &mut b); assert_eq!(b, [1, 1]);
        assert_eq!(m.outs[1].eval(&b), 0.75);
    }
    #[test]
    fn sl2_model_refuses() {
        let b = file();
        let no = |b: &[u8], w: Option<&str>, n: &[&str]| Model2::from_bytes(b, w, n).unwrap_err();
        assert!(Model2::from_bytes(&b, Some(&sha_hex(&b).to_uppercase()), &["a", "b"]).is_ok());
        assert!(no(&b, Some("00"), &["a", "b"]).contains("wanted 00"));
        assert!(no(&b, None, &["b", "a"]).contains("input 1 \"b\" stands in another order"));
        assert!(no(&b, None, &["a"]).contains("input 1 \"b\" is none of this engine's 1"));
        assert!(no(&b[..b.len() - 1], None, &["a", "b"]).contains("too early"));
        let mut c = b.clone(); c.push(0); assert!(no(&c, None, &["a", "b"]).contains("left over"));
        assert!(no(b"SL1M\x01\0\0\0", None, &["a"]).contains("not an SL2M"));
        // a split that points at itself would never end
        let (e, mut m) = files(); m[20 + 6] = 0; let p = pack(&e, &m, &s(&["a", "b"]), &s(&["p", "v"]), serde_json::Value::Null).unwrap();
        assert!(no(&p, None, &["a", "b"]).contains("bad split"));
        let (mut e, m) = files(); e[..4].copy_from_slice(&5f32.to_le_bytes()); let p = pack(&e, &m, &s(&["a", "b"]), &s(&["p", "v"]), serde_json::Value::Null).unwrap();
        assert!(no(&p, None, &["a", "b"]).contains("do not rise"));
        let (e, m) = files();
        assert!(pack(&e, &m, &s(&["a", "b"]), &s(&["p"]), serde_json::Value::Null).unwrap_err().contains("2 models, 1 output names"));
        assert!(pack(&e, &m[..m.len() - 2], &s(&["a", "b"]), &s(&["p", "v"]), serde_json::Value::Null).is_err());
        assert!(no(&pack(&e, &m, &s(&["a", "b"]), &s(&["p", "p"]), serde_json::Value::Null).unwrap(), None, &["a", "b"]).contains("two outputs"));
    }
}
