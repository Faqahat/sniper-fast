// =====================================================================================================================
// dip112 SWEEP (sw1): THE MODEL FILE, the pure part. The study's two forests (scikit-learn's histogram trees over 62 inputs: H = the chance that a try behind this
// holder buys, V = what a buy is worth in 0.001 SOL) and its measured landing patterns, in ONE flat file, SW1M, written by tools/sw1_export.py. Numbers are kept as the
// f64 the trees were fitted with: the same bits as the study's `predict`. The engine refuses another sha256 than the control file's and any other input or order.
//   b"SW1M\x01\0\0\0", u32 length of the JSON head, the head {name, inputs[62], h {base, trees, nodes}, v {base, trees, nodes}, patterns, tries, sub, rule, trained_on,
//   slot}, then for h and for v: the trees' first nodes (u32 each) and the nodes (value f64, cut f64, input u16, left u16, right u16, flags u16: 1 = a leaf, 2 = no
//   number goes left), then the patterns: tries of each (u8), slot offset of every try (i8), its part of the block (f64), the study's 256 of them for the labels (u16).
//   Little endian. A node's `left` / `right` count from its own tree's first node.
// THE WALK is scikit-learn's: a value <= the cut goes left, no number where the node says; base first, then tree after tree in f64; H through 1 / (1 + e^-sum).
// =====================================================================================================================
use sha2::Digest;

pub const MAGIC: [u8; 8] = *b"SW1M\x01\0\0\0";
pub const NF: usize = 62;
/// the inputs in the model's order: 47 of the coin and the holder, 15 of what tries behind his earlier sales paid
pub const INPUTS: [&str; NF] = ["v", "age", "ntr", "dtr", "b1", "b3", "b10", "b30", "b100", "s1", "s3", "s10", "s30", "s100", "n3", "n10", "n30", "rmaxr", "r10", "r30", "nbig", "over", "csales", "cr1", "dbig", "nw30", "nhold", "full", "worth", "rank",
    "creator", "nbuy", "nsell", "dbuy", "dsell", "dfirst", "cin", "cout", "prof", "lastfrac", "lbs", "peakr", "hrank1", "bal2", "nb5", "r3", "fbage", "rn", "rnw", "rf", "rv", "ra", "rvw", "raw", "rsf", "ropen", "rlast", "rc", "hz", "hzw", "kind", "gap"];
const MAX_TREES: usize = 4_000;
const MAX_NODES: usize = 400_000;
const NB: usize = 24;

#[derive(Clone, Copy, Debug)]
struct Node { v: f64, cut: f64, f: u16, l: u16, r: u16, fl: u16 }
#[derive(Clone, Debug)]
pub struct Forest { base: f64, first: Vec<u32>, n: Vec<Node> }
impl Forest {
    #[inline]
    pub fn raw(&self, x: &[f64; NF]) -> f64 {
        let mut s = self.base;
        for &a in &self.first {
            let mut i = a as usize;
            loop {
                let n = &self.n[i];
                if n.fl & 1 != 0 { s += n.v; break; }
                let y = x[n.f as usize];
                let left = if y.is_nan() { n.fl & 2 != 0 } else { y <= n.cut };
                i = a as usize + if left { n.l } else { n.r } as usize;
            }
        }
        s
    }
    pub fn trees(&self) -> usize { self.first.len() }
}
/// THE LANDING PATTERNS: what one coin-slot's landed tries looked like (r148's real SELLER coin-slots): how many slots behind the target each stood and at which part of the block
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pats { pub n: usize, pub c: Vec<u8>, o: Vec<i8>, f: Vec<f64>, at: Vec<u32> }
impl Pats {
    pub fn new(c: Vec<u8>, o: Vec<i8>, f: Vec<f64>) -> Result<Pats, String> {
        let t: usize = c.iter().map(|x| *x as usize).sum();
        if c.is_empty() || o.len() != t || f.len() != t || f.iter().any(|x| !(0.0..=1.0).contains(x)) { return Err(format!("{} patterns of {t} tries, {} and {} given", c.len(), o.len(), f.len())); }
        let mut at = vec![0u32];
        for x in &c { at.push(at.last().unwrap() + *x as u32); }
        Ok(Pats { n: c.len(), c, o, f, at })
    }
    /// the tries of pattern `z`: (slots behind the target, part of the block)
    #[inline]
    pub fn of(&self, z: usize) -> impl Iterator<Item = (i8, f64)> + '_ { let (a, b) = (self.at[z] as usize, self.at[z + 1] as usize); self.o[a..b].iter().copied().zip(self.f[a..b].iter().copied()) }
    fn part(&self, k: &[u16]) -> Pats {
        let (mut c, mut o, mut f) = (Vec::new(), Vec::new(), Vec::new());
        for z in k { c.push(self.c[*z as usize]); for (a, b) in self.of(*z as usize) { o.push(a); f.push(b); } }
        Pats::new(c, o, f).unwrap_or_default()
    }
}
/// THE RULE of the study's candidate: the file's words, what the keys stand on when the control file says nothing
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule { pub h: f64, pub v: f64, pub late: u64, pub quiet: u64, pub cap: u64 }
#[derive(Clone, Debug)]
pub struct Model { pub name: String, pub sha256: String, pub head: serde_json::Value, h: Forest, v: Forest, /// all patterns (the paper), the study's 256 (the labels behind the sellers' records)
    pub all: Pats, pub sub: Pats, pub rule: Rule }

pub fn sha_hex(b: &[u8]) -> String { sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
fn expit(x: f64) -> f64 { 1.0 / (1.0 + (-x).exp()) }

impl Model {
    /// the file's bytes; `want`: the sha256 it must have (None: tools only)
    pub fn from_bytes(b: &[u8], want: Option<&str>) -> Result<Model, String> {
        let sha = sha_hex(b);
        if let Some(w) = want { if !w.eq_ignore_ascii_case(&sha) { return Err(format!("sha256 {sha}, wanted {w}")); } }
        let mut o = 0usize;
        let mut take = |n: usize| -> Result<&[u8], String> { let s = o.checked_add(n).and_then(|e| b.get(o..e)).ok_or("the file ends too early")?; o += n; Ok(s) };
        if take(8)? != MAGIC { return Err("not an SW1M file".into()); }
        let hl = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let h: serde_json::Value = serde_json::from_slice(take(hl)?).map_err(|e| format!("head: {e}"))?;
        let names: Vec<&str> = h["inputs"].as_array().ok_or("no inputs")?.iter().map(|x| x.as_str().unwrap_or("?")).collect();
        if names != INPUTS { let i = names.iter().zip(INPUTS).position(|(a, b)| *a != b).unwrap_or(names.len().min(NF)); return Err(format!("{} inputs, this engine makes {NF}; the first that differs is number {i}: \"{}\"", names.len(), names.get(i).unwrap_or(&"none"))); }
        let mut forest = |w: &str| -> Result<Forest, String> {
            let j = &h[w];
            let base = j["base"].as_f64().filter(|x| x.is_finite()).ok_or(format!("{w}: no base"))?;
            let (t, n) = (j["trees"].as_u64().unwrap_or(0) as usize, j["nodes"].as_u64().unwrap_or(0) as usize);
            if t == 0 || t > MAX_TREES || n < t || n > MAX_NODES { return Err(format!("{w}: {t} trees of {n} nodes")); }
            let first: Vec<u32> = take(4 * t)?.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            if first[0] != 0 || first.windows(2).any(|w| w[0] >= w[1]) || *first.last().unwrap() as usize >= n { return Err(format!("{w}: its trees do not follow each other")); }
            let d = |c: &[u8], a: usize| f64::from_le_bytes(c[a..a + 8].try_into().unwrap());
            let u = |c: &[u8], a: usize| u16::from_le_bytes([c[a], c[a + 1]]);
            let v: Vec<Node> = take(NB * n)?.chunks_exact(NB).map(|c| Node { v: d(c, 0), cut: d(c, 8), f: u(c, 16), l: u(c, 18), r: u(c, 20), fl: u(c, 22) }).collect();
            for (k, a) in first.iter().enumerate() {
                let e = first.get(k + 1).map_or(n, |x| *x as usize) - *a as usize;
                for (i, x) in v[*a as usize..*a as usize + e].iter().enumerate() {
                    // (a branch only ever points forward inside its own tree: a walk always ends)
                    let ok = if x.fl & 1 != 0 { x.v.is_finite() } else { (x.f as usize) < NF && !x.cut.is_nan() && x.l as usize > i && x.r as usize > i && (x.l as usize) < e && (x.r as usize) < e };
                    if !ok || x.fl > 3 { return Err(format!("{w}: tree {k} node {i} is damaged")); }
                }
            }
            Ok(Forest { base, first, n: v })
        };
        let (fh, fv) = (forest("h")?, forest("v")?);
        let (np, nt, ns) = (h["patterns"].as_u64().unwrap_or(0) as usize, h["tries"].as_u64().unwrap_or(0) as usize, h["sub"].as_u64().unwrap_or(0) as usize);
        if np == 0 || np > 60_000 || nt == 0 || nt > 1_000_000 || ns == 0 || ns > np { return Err(format!("{np} patterns, {nt} tries, {ns} for the labels")); }
        let c = take(np)?.to_vec();
        let po = take(nt)?.iter().map(|x| *x as i8).collect();
        let pf = take(8 * nt)?.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
        let all = Pats::new(c, po, pf)?;
        let k: Vec<u16> = take(2 * ns)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        if k.iter().any(|x| *x as usize >= np) { return Err("a pattern for the labels that is not there".into()); }
        if o != b.len() { return Err("bytes left over".into()); }
        let r = &h["rule"];
        let rule = Rule { h: r["h"].as_f64().ok_or("no rule")?, v: r["v"].as_f64().ok_or("no rule")?, late: r["late"].as_u64().ok_or("no rule")?, quiet: r["quiet"].as_u64().ok_or("no rule")?, cap: r["cap"].as_u64().ok_or("no rule")? };
        let sub = all.part(&k);
        Ok(Model { name: h["name"].as_str().unwrap_or("?").into(), sha256: sha, h: fh, v: fv, all, sub, rule, head: h })
    }
    pub fn load(path: &str, want: Option<&str>) -> Result<Model, String> { Model::from_bytes(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?, want).map_err(|e| format!("{path}: {e}")) }
    fn wide(x: &[f32; NF]) -> [f64; NF] { std::array::from_fn(|i| x[i] as f64) }
    /// (the chance that a try buys, what a buy is worth in m) as the study stored them
    pub fn both(&self, x: &[f32; NF]) -> (f32, f32) { let w = Model::wide(x); (expit(self.h.raw(&w)) as f32, self.v.raw(&w) as f32) }
    /// the same, the second forest only where the first one is not under `h0`
    pub fn over(&self, x: &[f32; NF], h0: f32) -> Option<(f32, f32)> { let w = Model::wide(x); let h = expit(self.h.raw(&w)) as f32; (h >= h0).then(|| (h, self.v.raw(&w) as f32)) }
    pub fn trees(&self) -> usize { self.h.trees() + self.v.trees() }
    /// the last slot of the tapes it was fitted on (the head's word)
    pub fn slot(&self) -> Option<u32> { self.head["slot"].as_u64().map(|s| s as u32) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    /// a small file: H one tree on input 1 (no number: right), V two trees; `edit` may change the head
    pub fn file(rule: serde_json::Value, edit: impl Fn(&mut serde_json::Value)) -> Vec<u8> {
        let node = |v: f64, cut: f64, f: u16, l: u16, r: u16, fl: u16| { let mut b = Vec::new(); b.extend(v.to_le_bytes()); b.extend(cut.to_le_bytes()); for x in [f, l, r, fl] { b.extend(x.to_le_bytes()); } b };
        let mut h = serde_json::json!({"name": "t", "inputs": INPUTS.to_vec(), "h": {"base": -3.0, "trees": 1, "nodes": 3}, "v": {"base": 0.5, "trees": 2, "nodes": 4}, "patterns": 3, "tries": 5, "sub": 2, "rule": rule, "slot": 77});
        edit(&mut h);
        let h = serde_json::to_vec(&h).unwrap();
        let mut b = MAGIC.to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(&h);
        b.extend(0u32.to_le_bytes()); b.extend(node(0.0, 10.0, 1, 1, 2, 0)); b.extend(node(3.0, 0.0, 0, 0, 0, 1)); b.extend(node(-1.0, 0.0, 0, 0, 0, 1));
        b.extend(0u32.to_le_bytes()); b.extend(3u32.to_le_bytes()); b.extend(node(0.0, 2.0, 0, 1, 2, 2)); b.extend(node(6.0, 0.0, 0, 0, 0, 1)); b.extend(node(-6.0, 0.0, 0, 0, 0, 1)); b.extend(node(1.25, 0.0, 0, 0, 0, 1));
        b.extend([2u8, 0, 3]); b.extend([0u8, 1, 255, 0, 1]); for x in [0.25f64, 0.5, 0.75, 0.125, 1.0] { b.extend(x.to_le_bytes()); } for x in [0u16, 2] { b.extend(x.to_le_bytes()); }
        b
    }
    pub fn rule() -> serde_json::Value { serde_json::json!({"h": 0.02, "v": 5.0, "late": 1, "quiet": 1, "cap": 6}) }
    #[test]
    fn sw1_model_walk() {
        let m = Model::from_bytes(&file(rule(), |_| {}), None).unwrap();
        let mut x = [0f32; NF];
        x[1] = 10.0; x[0] = 2.0;
        assert_eq!(m.both(&x), (0.5, 7.75), "the cut itself goes left");
        x[1] = 10.5; x[0] = 2.5;
        assert_eq!(m.both(&x), (expit(-4.0) as f32, -4.25));
        x[1] = f32::NAN; x[0] = f32::NAN;
        assert_eq!(m.both(&x), (expit(-4.0) as f32, 7.75), "no number: where the node says");
        assert_eq!((m.over(&x, 0.02), m.over(&x, 0.01).is_some(), m.trees(), m.slot(), m.rule), (None, true, 3, Some(77), Rule { h: 0.02, v: 5.0, late: 1, quiet: 1, cap: 6 }));
        // the patterns, and the ones for the labels
        assert_eq!((m.all.n, m.all.of(0).collect::<Vec<_>>(), m.all.of(1).count(), m.all.of(2).collect::<Vec<_>>()), (3, vec![(0, 0.25), (1, 0.5)], 0, vec![(-1, 0.75), (0, 0.125), (1, 1.0)]));
        assert_eq!((m.sub.n, m.sub.of(1).collect::<Vec<_>>()), (2, m.all.of(2).collect()));
    }
    #[test]
    fn sw1_model_refuses() {
        let b = file(rule(), |_| {});
        let no = |b: &[u8], w: Option<&str>| Model::from_bytes(b, w).unwrap_err();
        assert!(Model::from_bytes(&b, Some(&sha_hex(&b).to_uppercase())).is_ok() && no(&b, Some("00")).contains("wanted 00"));
        for n in 0..b.len() { assert!(Model::from_bytes(&b[..n], None).is_err(), "cut at {n}"); }
        let mut c = b.clone(); c.push(0); assert!(no(&c, None).contains("left over"));
        assert!(no(b"SL2M\x01\0\0\0", None).contains("not an SW1M"));
        assert!(no(&file(rule(), |h| { h["inputs"].as_array_mut().unwrap().swap(3, 4); }), None).contains("number 3: \"b1\""));
        assert!(no(&file(rule(), |h| { h["inputs"].as_array_mut().unwrap().pop(); }), None).contains("61 inputs"));
        assert!(no(&file(serde_json::Value::Null, |_| {}), None).contains("no rule"));
        assert!(no(&file(rule(), |h| h["h"]["trees"] = 0.into()), None).contains("0 trees"));
        // a branch that points at itself, at another tree, an input that is not there, a leaf without a number
        let at = b.windows(8).position(|w| w == 10f64.to_le_bytes()).unwrap() - 8;
        for (o, v) in [(18, 0u16), (20, 3), (16, 62), (22, 4)] { let mut c = b.clone(); c[at + o..at + o + 2].copy_from_slice(&v.to_le_bytes()); assert!(no(&c, None).contains("tree 0 node 0 is damaged"), "{o}"); }
        let mut c = b.clone(); c[at + 24..at + 32].copy_from_slice(&f64::NAN.to_le_bytes()); assert!(no(&c, None).contains("tree 0 node 1 is damaged"));
    }
}
