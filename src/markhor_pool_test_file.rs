/// A POOLS MODEL FILE FOR THE TESTS (of the core and of the engine: this text is read in at both): a gate of one leaf (chance `gate`), twelve forests of one tree: the chance is `p` while input `split.0`'s bin is up to
/// `split.1`, else about 0; the money of a buy `v`, the share of the tries that buy `f`
pub fn mk2q_file(names: &[String], name: &str, slot: u32, gate: f64, p: f32, v: f32, f: f32, split: (i16, u8)) -> Vec<u8> {
    let logit = |p: f64| (p / (1.0 - p)).ln(); let mut b: Vec<u8> = Vec::new(); for _ in names { for e in 0..250 { b.extend((e as f32).to_le_bytes()); } }
    b.extend(logit(gate).to_le_bytes()); b.extend(1i32.to_le_bytes()); b.extend(1i32.to_le_bytes()); b.extend(0i32.to_le_bytes()); b.extend(0i32.to_le_bytes()); b.extend(0f32.to_le_bytes()); b.extend([0u8; 8]); b.extend([1u8, 1, 0, 0]); b.extend(0f32.to_le_bytes());
    let mut fs = Vec::new();
    for (i, part) in ["chance", "money", "share"].iter().enumerate() { for k in 0..4 {
        for x in [split.0, -1, -1, 1, 0, 0, 2, 0, 0] { b.extend(x.to_le_bytes()); } b.extend([split.1, 0, 0]); for x in [0f32, 0.0, if i == 0 { -30.0 } else { 0.0 }] { b.extend(x.to_le_bytes()); }
        let base = [logit(p as f64) as f32, v, f][i].to_bits(); fs.push(serde_json::json!({"name": format!("{part} {k}"), "trees": 1, "nodes": 3, "base": base}));
    } }
    let h = serde_json::to_vec(&serde_json::json!({"name": name, "inputs": names, "edges": vec![250; names.len()], "forests": fs, "slot": slot, "upto": "a test", "tapes": 1})).unwrap(); let mut o = b"MK2Q\x01\0\0\0".to_vec(); o.extend((h.len() as u32).to_le_bytes()); o.extend(h); o.extend(b); o
}
/// the wallets' records in the engine's file: (wallet, its 124 bytes)
pub fn mk2w_file(slot: u32, v: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let h = serde_json::to_vec(&serde_json::json!({"name": "a test's", "slot": slot, "wallets": v.len(), "bytes": 124})).unwrap(); let mut o = b"MK2W\x01\0\0\0".to_vec(); o.extend((h.len() as u32).to_le_bytes()); o.extend(h); for x in v { o.extend(x.0.to_le_bytes()); } for x in v { assert_eq!(x.1.len(), 124); o.extend(&x.1); } o
}
