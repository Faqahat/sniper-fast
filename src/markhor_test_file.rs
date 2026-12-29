/// A MODEL FILE FOR THE TESTS (of the core and of the engine: this text is read in at both): a gate of two leaves (chance `gate`, money 0.05), five models of one tree whose chance is `p` at every limit while input
/// `split.0` is up to `split.1`, else about 0, and whose money is `v` + 0.001 x the model's number (normal, cautious); step 2 says the promise itself, in proportion to the size
pub fn mk2_file(names: &[&str], name: &str, slot: u32, gate: f32, p: f32, v: [f32; 2], split: (usize, u8)) -> Vec<u8> {
    let logit = |p: f32| (p / (1.0 - p)).ln(); let ni = names.len(); let mut body: Vec<u8> = Vec::new();
    for _ in 0..ni { for e in 0..253 { body.extend((e as f32).to_le_bytes()); } }
    // the gate: one node, a leaf
    for x in [0.0f32, 0.0] { for w in [-1i16, 0, 0] { body.extend(w.to_le_bytes()); } body.push(0); body.extend(x.to_le_bytes()); }
    let g = |n: &str, l: bool, b: f32| serde_json::json!({"name": n, "logistic": l, "base": b.to_bits(), "trees": 1, "nodes": 1});
    let mut models = Vec::new();
    for (k, t) in ["m0", "m1", "n0", "n1", "n2"].iter().enumerate() { for (w, o) in [("chance", 4usize), ("money", 8)] {
        for x in [split.0 as i16, -1, -1, 1, 0, 0, 2, 0, 0, 0, 0, 1] { body.extend(x.to_le_bytes()); } body.extend([split.1, 0, 0]);
        for leaf in 0..2 { for _ in 0..o { body.extend(if w == "chance" && leaf == 1 { -30f32 } else { 0.0 }.to_le_bytes()); } }
        let base: Vec<u32> = (0..o).map(|i| if w == "chance" { logit(p) } else { v[i % 2] + 0.001 * k as f32 }.to_bits()).collect();
        models.push(serde_json::json!({"name": format!("{t} {w}"), "logistic": w == "chance", "base": base, "lr": 1.0, "trees": 1, "nodes": 3, "leaves": 2, "outputs": o}));
    } }
    // step 2: x1 = 20 (cautious - cost), x2 = 20 (normal - cautious)
    for r in 0..18 { for z in 0..12 { body.extend(match (r, z % 2) { (1, _) | (2, 0) => 0.05f64, _ => 0.0 }.to_le_bytes()); } }
    let h = serde_json::to_vec(&serde_json::json!({"name": name, "inputs": names, "edges": 253, "gate": [g("chance", true, logit(gate)), g("money", false, 0.05)], "models": models, "slot": slot, "upto": "a test", "tapes": 1})).unwrap();
    let mut b = b"MK2M\x01\0\0\0".to_vec(); b.extend((h.len() as u32).to_le_bytes()); b.extend(h); b.extend(body); b
}
