// =====================================================================================================================
// dip100 SELLER (sl1): THE MODEL, the pure part. Agent YOUNG's frozen score (~/sniper-studies/sniper-onearm-1225/young, SPEC.md):
//   score = P(the holder sells and the price is 5% lower in the landing slot) x E(value | he sells), in SOL at 0.49
// two boosted-tree models (200 trees each) on the same 143 inputs, trained by scikit-learn, written by ops/sl1/export_model.py into ONE flat
// file (SL1M). The file is NOT in the repo and not in the binary: the engine reads it at start and refuses any other sha256 than SHA256.
// THE WALK is scikit-learn's: the f32 input widened to f64; missing (NaN): the side the training chose; else left when input <= threshold.
// A SECOND MODEL (agent N89) has its own records and inputs: it comes as a second `Scorer` next to `seller::Core` (src/seller.rs).
// =====================================================================================================================
use sha2::Digest;

/// the frozen model's export (from FROZEN_norec.pkl 25c08315...6d66)
pub const SHA256: &str = "dd5452629b4056a82c7f5a15ff6688f0c85871dc5741c9e366b3738027eb9982";
pub const MAGIC: [u8; 8] = *b"SL1M\x01\0\0\0";
/// inputs of the coin / of the named holder / together
pub const NC: usize = 118;
pub const NH: usize = 25;
pub const NF: usize = NC + NH;

/// one node, 16 bytes: a split (the threshold, the input, the children inside the tree) or a leaf (`v` = its value)
#[derive(Clone, Copy, Debug)]
#[repr(C)]
struct Node { v: f64, f: u16, l: u16, r: u16, fl: u16 }
const LEAF: u16 = 1;
const MISS_LEFT: u16 = 2;

#[derive(Clone, Debug)]
struct Ens { base: f64, sigmoid: bool, nodes: Vec<Node>, roots: Vec<u32> }
impl Ens {
    #[inline]
    fn raw(&self, x: &[f32; NF]) -> f64 {
        let mut s = self.base;
        for &r in &self.roots {
            let t = &self.nodes[r as usize..];
            let mut i = 0usize;
            loop {
                let n = &t[i];
                if n.fl & LEAF != 0 { s += n.v; break; }
                let a = x[n.f as usize] as f64;
                let left = if a.is_nan() { n.fl & MISS_LEFT != 0 } else { a <= n.v };
                i = if left { n.l } else { n.r } as usize;
            }
        }
        s
    }
    #[inline]
    fn eval(&self, x: &[f32; NF]) -> f64 { let r = self.raw(x); if self.sigmoid { 1.0 / (1.0 + (-r).exp()) } else { r } }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pv { pub p: f64, pub v: f64 }
impl Pv {
    /// the score in SOL, as the study made it (both parts as f32, their product as f32)
    #[inline]
    pub fn ev(&self) -> f32 { self.p as f32 * self.v as f32 }
}

#[derive(Clone, Debug)]
pub struct Model { pub name: String, pub sha256: String, pub source: String, pub train: serde_json::Value, pub names: Vec<String>, p: Ens, v: Ens }
impl Model {
    /// the file's bytes; `want`: the sha256 it must have (None: not checked: tools only)
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Model, String> {
        let sha: String = sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect();
        if let Some(w) = want { if !w.eq_ignore_ascii_case(&sha) { return Err(format!("sha256 {sha}, wanted {w}")); } }
        let mut o = 0usize;
        let mut take = |n: usize| -> Result<&[u8], String> { let s = b.get(o..o + n).ok_or("the file ends too early")?; o += n; Ok(s) };
        if take(8)? != MAGIC { return Err("not an SL1M file".into()); }
        let hl = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let h: serde_json::Value = serde_json::from_slice(take(hl)?).map_err(|e| format!("head: {e}"))?;
        let names: Vec<String> = h["names"].as_array().ok_or("no names")?.iter().filter_map(|x| x.as_str().map(String::from)).collect();
        if names.len() != NF { return Err(format!("{} inputs, wanted {NF}", names.len())); }
        // the inputs' names and order are part of the contract with src/seller.rs
        for (i, (a, b)) in names.iter().zip(crate::seller::input_names()).enumerate() { if *a != b { return Err(format!("input {i} is \"{a}\", wanted \"{b}\"")); } }
        let ms = h["models"].as_array().filter(|m| m.len() == 2).ok_or("not two models")?;
        let mut es = Vec::new();
        for m in ms {
            let (base, nt) = (m["base"].as_f64().ok_or("no base")?, m["trees"].as_u64().ok_or("no tree count")? as usize);
            let sigmoid = match m["kind"].as_str() { Some("sigmoid") => true, Some("identity") => false, k => return Err(format!("kind {k:?}")) };
            let (mut nodes, mut roots) = (Vec::new(), Vec::new());
            for t in 0..nt {
                let n = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
                if n == 0 || n > 65_535 { return Err(format!("tree {t}: {n} nodes")); }
                roots.push(nodes.len() as u32);
                let raw = take(n * 16)?;
                for (i, c) in raw.chunks_exact(16).enumerate() {
                    let u = |k: usize| u16::from_le_bytes(c[k..k + 2].try_into().unwrap());
                    let nd = Node { v: f64::from_le_bytes(c[..8].try_into().unwrap()), f: u(8), l: u(10), r: u(12), fl: u(14) };
                    // a walk always ends: children lie behind their parent; no NaN threshold or value
                    if nd.v.is_nan() || nd.fl & !(LEAF | MISS_LEFT) != 0 { return Err(format!("tree {t} node {i}: bad")); }
                    if nd.fl & LEAF == 0 && (nd.f as usize >= NF || nd.l as usize <= i || nd.r as usize <= i || nd.l as usize >= n || nd.r as usize >= n) { return Err(format!("tree {t} node {i}: bad split")); }
                    nodes.push(nd);
                }
            }
            es.push(Ens { base, sigmoid, nodes, roots });
        }
        if o != b.len() { return Err("bytes left over".into()); }
        let v = es.pop().unwrap(); let p = es.pop().unwrap();
        if !p.sigmoid || v.sigmoid { return Err("the models' kinds".into()); }
        Ok(Model { name: h["name"].as_str().unwrap_or("?").into(), sha256: sha, source: h["source_sha256"].as_str().unwrap_or("?").into(), train: h["train"].clone(), names, p, v })
    }
    pub fn load(path: &str, want: Option<&str>) -> Result<Model, String> { Model::from_bytes(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?, want).map_err(|e| format!("{path}: {e}")) }
    #[inline]
    pub fn eval(&self, x: &[f32; NF]) -> Pv { Pv { p: self.p.eval(x), v: self.v.eval(x) } }
    pub fn trees(&self) -> usize { self.p.roots.len() + self.v.roots.len() }
}
