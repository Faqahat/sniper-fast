// =====================================================================================================================
// dip63: ONE GENERIC TREE-ENSEMBLE EVALUATOR (pure). sklearn HistGradientBoosting{Regressor,Classifier} on numeric data, exported
// node by node (the LR1 export format, /home/it/sniper-handoff/dip62s/lr1_model_export.py; PF1: pf1_model.py export_trees):
//   {"base": f64, "base_bits": u64, "trees": [{"f": [i32], "t": [f64], "tb": [u64], "ml": [0|1], "l": [i32], "r": [i32],
//                                             "v": [f64], "vb": [u64], "leaf": [0|1]}], ...}
//   raw score = base + the leaves in tree order (the same order of additions as sklearn's _raw_predict and the Python walk: bit for
//   bit); a split node sends x <= threshold left, NaN by its "ml" flag (missing_go_to_left); the inputs are f32 (widened to f64 for
//   the compare, as sklearn's float64 copy of a float32 matrix).
//   Thresholds, leaves and the base come from their IEEE bits when the file has them ("tb" / "vb" / "base_bits"), else the decimal.
//   sklearn writes +inf as the threshold of a "missing vs present" split: JSON has no inf, so the export writes +/-f64::MAX (in "t"
//   and "tb" alike); x <= f64::MAX holds for every finite input, so the decision is the same.
//   A bad file is refused as a whole (Err names the tree / node); the self test (`selftest`) checks the file's own rows.
// LR1 / DX1 / HM1 keep their own evaluators (unchanged); PF1 (src/pf1.rs) uses this one.
// =====================================================================================================================

/// one tree: parallel node arrays (index 0 = the root)
#[derive(Clone, Debug, PartialEq)]
pub struct Tree { f: Vec<u32>, t: Vec<f64>, ml: Vec<bool>, l: Vec<u32>, r: Vec<u32>, v: Vec<f64>, leaf: Vec<bool> }

/// the ensemble: base + the trees, over `nf` inputs
#[derive(Clone, Debug, PartialEq)]
pub struct Ensemble { pub base: f64, pub nf: usize, trees: Vec<Tree> }

/// a number from its IEEE bits when given, else its decimal
fn f64_of(v: &serde_json::Value, bits: Option<&serde_json::Value>) -> Option<f64> {
    match bits.filter(|b| !b.is_null()) { Some(b) => b.as_u64().map(f64::from_bits), None => v.as_f64() }
}

impl Ensemble {
    pub fn trees(&self) -> usize { self.trees.len() }
    pub fn nodes(&self) -> usize { self.trees.iter().map(|t| t.f.len()).sum() }

    /// the ensemble of a model file's JSON over `nf` inputs (every split's feature index < nf)
    pub fn from_json(j: &serde_json::Value, nf: usize) -> Result<Ensemble, String> {
        let base = f64_of(&j["base"], j.get("base_bits")).filter(|b| b.is_finite()).ok_or("no finite \"base\"")?;
        let ts = j["trees"].as_array().filter(|a| !a.is_empty()).ok_or("no \"trees\"")?;
        let mut trees = Vec::with_capacity(ts.len());
        for (ti, t) in ts.iter().enumerate() {
            let arr = |k: &str| t[k].as_array().ok_or_else(|| format!("tree {ti}: no \"{k}\""));
            let (f, th, ml, l, r, v, lf) = (arr("f")?, arr("t")?, arr("ml")?, arr("l")?, arr("r")?, arr("v")?, arr("leaf")?);
            let (tb, vb) = (t.get("tb").and_then(|x| x.as_array()), t.get("vb").and_then(|x| x.as_array()));
            let n = f.len();
            if n == 0 || [th.len(), ml.len(), l.len(), r.len(), v.len(), lf.len()].iter().any(|x| *x != n) || tb.is_some_and(|a| a.len() != n) || vb.is_some_and(|a| a.len() != n) {
                return Err(format!("tree {ti}: its arrays differ in length"));
            }
            let mut tr = Tree { f: Vec::with_capacity(n), t: Vec::with_capacity(n), ml: Vec::with_capacity(n), l: Vec::with_capacity(n), r: Vec::with_capacity(n), v: Vec::with_capacity(n), leaf: Vec::with_capacity(n) };
            for i in 0..n {
                let leaf = match lf[i].as_u64() { Some(0) => false, Some(1) => true, _ => return Err(format!("tree {ti} node {i}: \"leaf\" is not 0 / 1")) };
                let mlb = match ml[i].as_u64() { Some(0) => false, Some(1) => true, _ => return Err(format!("tree {ti} node {i}: \"ml\" is not 0 / 1")) };
                if leaf {
                    let val = f64_of(&v[i], vb.map(|a| &a[i])).filter(|x| x.is_finite()).ok_or_else(|| format!("tree {ti} node {i}: no finite leaf value"))?;
                    tr.f.push(0); tr.t.push(0.0); tr.ml.push(mlb); tr.l.push(0); tr.r.push(0); tr.v.push(val); tr.leaf.push(true);
                    continue;
                }
                let fi = f[i].as_i64().ok_or_else(|| format!("tree {ti} node {i}: \"f\""))?;
                let (li, ri) = (l[i].as_i64().unwrap_or(-1), r[i].as_i64().unwrap_or(-1));
                // children strictly after the node (no cycle), inside the tree; the feature one of the inputs
                if fi < 0 || fi as usize >= nf || li <= i as i64 || ri <= i as i64 || li as usize >= n || ri as usize >= n {
                    return Err(format!("tree {ti} node {i}: a bad split (feature {fi} of {nf}, children {li} / {ri} of {n})"));
                }
                let thr = f64_of(&th[i], tb.map(|a| &a[i])).filter(|x| !x.is_nan()).ok_or_else(|| format!("tree {ti} node {i}: no threshold"))?;
                tr.f.push(fi as u32); tr.t.push(thr); tr.ml.push(mlb); tr.l.push(li as u32); tr.r.push(ri as u32); tr.v.push(0.0); tr.leaf.push(false);
            }
            // every node reachable from the root ends at a leaf (children > parent: a walk always ends)
            trees.push(tr);
        }
        Ok(Ensemble { base, nf, trees })
    }

    /// THE RAW SCORE of the f32 inputs `x` (x.len() >= nf; NaN = missing): base + the leaves in tree order
    pub fn predict(&self, x: &[f32]) -> f64 {
        let mut s = self.base;
        for t in &self.trees {
            let mut i = 0usize;
            while !t.leaf[i] {
                let xv = x[t.f[i] as usize] as f64;
                i = (if xv.is_nan() { if t.ml[i] { t.l[i] } else { t.r[i] } } else if xv <= t.t[i] { t.l[i] } else { t.r[i] }) as usize;
            }
            s += t.v[i];
        }
        s
    }

    /// THE SELF TEST: `rows` = [{"x": [f32 | null] (nf values), "raw": f64, "raw_bits": u64}, ...]; Ok((rows, max |diff|, bit-identical
    /// rows)) when every row is within `tol` of the file's own score (its bits when given); Err otherwise (or with fewer than `min` rows)
    pub fn selftest(&self, rows: &serde_json::Value, tol: f64, min: usize) -> Result<(usize, f64, usize), String> {
        let st = rows.as_array().ok_or("no \"selftest\"")?;
        if st.len() < min { return Err(format!("the self test has {} rows (at least {min} needed)", st.len())); }
        let (mut worst, mut exact) = (0f64, 0usize);
        let mut x = vec![0f32; self.nf];
        for (i, r) in st.iter().enumerate() {
            let xs = r["x"].as_array().filter(|a| a.len() == self.nf).ok_or_else(|| format!("selftest row {i}: not {} inputs", self.nf))?;
            for (k, v) in xs.iter().enumerate() { x[k] = if v.is_null() { f32::NAN } else { v.as_f64().ok_or_else(|| format!("selftest row {i}: input {k} is not a number"))? as f32 }; }
            let want = f64_of(&r["raw"], r.get("raw_bits")).ok_or_else(|| format!("selftest row {i}: no \"raw\""))?;
            let got = self.predict(&x);
            if got.to_bits() == want.to_bits() { exact += 1; }
            let d = (got - want).abs();
            if !(d <= tol) { return Err(format!("the self test FAILED at row {i}: {got:e} vs the file's {want:e} (|diff| {d:e} > {tol:e})")); }
            worst = worst.max(d);
        }
        Ok((st.len(), worst, exact))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> serde_json::Value {
        // root: x0 <= 1.5 (NaN right) -> leaf 0.25 | node 2: x1 <= f64::MAX (NaN left) -> leaf -1 | leaf 2
        serde_json::json!({"base": 0.5, "trees": [
            {"f": [0, -1, 1, -1, -1], "t": [1.5, 0.0, f64::MAX, 0.0, 0.0], "ml": [0, 0, 1, 0, 0], "l": [1, 0, 3, 0, 0], "r": [2, 0, 4, 0, 0],
             "v": [0.0, 0.25, 0.0, -1.0, 2.0], "leaf": [0, 1, 0, 1, 1]}]})
    }

    #[test]
    fn gbt_walk_left_right_nan_and_max_threshold() {
        let e = Ensemble::from_json(&tiny(), 2).unwrap();
        assert_eq!((e.trees(), e.nodes()), (1, 5));
        assert_eq!(e.predict(&[1.0, 0.0]), 0.75, "x0 <= 1.5 left");
        assert_eq!(e.predict(&[1.5, 0.0]), 0.75, "equal goes left");
        assert_eq!(e.predict(&[2.0, 3.0e38]), -0.5, "a finite input is <= f64::MAX (sklearn's +inf split)");
        assert_eq!(e.predict(&[2.0, f32::NAN]), -0.5, "NaN by ml = left");
        assert_eq!(e.predict(&[f32::NAN, 0.0]), -0.5, "NaN at the root: ml 0 = right");
    }

    #[test]
    fn gbt_refuses_a_bad_file() {
        let mut j = tiny();
        assert!(Ensemble::from_json(&j, 1).unwrap_err().contains("bad split"), "a feature index outside the inputs");
        j["trees"][0]["l"][0] = 0.into();
        assert!(Ensemble::from_json(&j, 2).unwrap_err().contains("bad split"), "a child not after its node");
        let mut j = tiny(); j["trees"][0]["v"] = serde_json::json!([0.0, 0.25]);
        assert!(Ensemble::from_json(&j, 2).unwrap_err().contains("length"));
        let mut j = tiny(); j["trees"][0]["leaf"][1] = 2.into();
        assert!(Ensemble::from_json(&j, 2).is_err());
        let mut j = tiny(); j["base"] = serde_json::Value::Null;
        assert!(Ensemble::from_json(&j, 2).is_err());
        let mut j = tiny(); j["trees"] = serde_json::json!([]);
        assert!(Ensemble::from_json(&j, 2).is_err());
    }

    #[test]
    fn gbt_bits_win_over_decimals() {
        let mut j = tiny();
        // the decimal says 9.0 but the bits say 0.25: the bits are the value
        j["trees"][0]["v"][1] = 9.0.into();
        j["trees"][0]["vb"] = serde_json::json!([0u64, 0.25f64.to_bits(), 0u64, (-1.0f64).to_bits(), 2.0f64.to_bits()]);
        j["base_bits"] = 0.5f64.to_bits().into();
        assert_eq!(Ensemble::from_json(&j, 2).unwrap().predict(&[1.0, 0.0]), 0.75);
    }

    #[test]
    fn gbt_selftest_rows() {
        let e = Ensemble::from_json(&tiny(), 2).unwrap();
        let ok = serde_json::json!([{"x": [1.0, 0.0], "raw": 0.75, "raw_bits": 0.75f64.to_bits()}, {"x": [2.0, null], "raw": -0.5}]);
        assert_eq!(e.selftest(&ok, 1e-9, 2).unwrap(), (2, 0.0, 2));
        assert!(e.selftest(&ok, 1e-9, 3).unwrap_err().contains("at least 3"));
        let bad = serde_json::json!([{"x": [1.0, 0.0], "raw": 0.7500001}]);
        assert!(e.selftest(&bad, 1e-9, 1).unwrap_err().contains("FAILED"));
        let short = serde_json::json!([{"x": [1.0], "raw": 0.75}]);
        assert!(e.selftest(&short, 1e-9, 1).is_err());
    }

    /// THE FIXTURE PARITY (testdata/pf1/model_fixture.json: 1,247 rows the Python walk / sklearn scored): every raw score bit-identical,
    /// and the file's own 64 self-test rows too
    #[test]
    fn gbt_pf1_model_fixture_bit_identical() {
        let m: serde_json::Value = serde_json::from_str(include_str!("../testdata/pf1/pf1_model.json")).unwrap();
        let nf = m["features"].as_array().unwrap().len();
        assert_eq!(nf, 54);
        let e = Ensemble::from_json(&m, nf).unwrap();
        assert_eq!(e.trees(), m["trees"].as_array().unwrap().len());
        let (n, worst, exact) = e.selftest(&m["selftest"], 1e-9, 64).unwrap();
        assert_eq!((n, exact), (64, 64), "self test bit-identical (max |diff| {worst:e})");
        let fx: serde_json::Value = serde_json::from_str(include_str!("../testdata/pf1/model_fixture.json")).unwrap();
        assert_eq!(fx["features"], m["features"]);
        let rows = fx["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1247);
        let tau = f64::from_bits(fx["tau_bits"].as_u64().unwrap());
        let (mut same, mut arms) = (0usize, 0usize);
        for (i, r) in rows.iter().enumerate() {
            let x: Vec<f32> = r["x"].as_array().unwrap().iter().map(|v| if v.is_null() { f32::NAN } else { v.as_f64().unwrap() as f32 }).collect();
            let got = e.predict(&x);
            let want = r["raw_bits"].as_u64().unwrap();
            assert_eq!(got.to_bits(), want, "row {i}: {got:e} vs {:e}", f64::from_bits(want));
            if got.to_bits() == want { same += 1; }
            assert_eq!(got >= tau, r["arm"].as_bool().unwrap(), "row {i}: the arm decision");
            if got >= tau { arms += 1; }
        }
        assert_eq!(same, 1247);
        assert!(arms > 0, "the fixture has arming rows");
    }
}
