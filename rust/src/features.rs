// features.rs — the three substrates' shared front end: K=3 tokenisation
// (pad ␀ U+2400), QTHE LAYER 0 8-bit ternary pack, wormhole slots, and the
// 2048-bin signed hash features + L2 norm. Port of src/features.mjs.
// Bigrams join with ∼ (U+223C); FNV rides UTF-16 LOW BYTES.

use crate::canon::{fnv1a64, Value};

pub const K: usize = 3;
pub const HB: usize = 2048; // 2^11 buckets, sealed
pub const WORMHOLE_WEIGHT: f64 = 0.3;
pub const QTHE_POSITION_WEIGHTS: [i64; 3] = [4, 2, 1];

pub const PAD: &str = "\u{2400}"; // ␀ (low byte 0x00)
pub const BIGRAM: char = '\u{223c}'; // ∼ (U+223C)

/// tokenOf(row): "kind/op[/args.op]" (Addendum A1 arg channel).
pub fn token_of(row: &Value) -> String {
    let kind = row.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let op = row.get("op").and_then(|v| v.as_str()).unwrap_or("");
    match row
        .get("args")
        .and_then(|a| a.get("op"))
        .and_then(|v| v.as_str())
    {
        Some(arg) if !arg.is_empty() => format!("{}/{}/{}", kind, op, arg),
        _ => format!("{}/{}", kind, op),
    }
}

/// contextTokens(rows, i): previous K rows as tokens, left-padded ␀/␀.
pub fn context_tokens(rows: &[Value], i: usize) -> Vec<String> {
    let start = i.saturating_sub(K);
    let mut out: Vec<String> = rows[start..i].iter().map(token_of).collect();
    while out.len() < K {
        out.insert(0, format!("{}/{}", PAD, PAD));
    }
    out
}

pub fn context_str(rows: &[Value], i: usize) -> String {
    context_tokens(rows, i).join("|")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pack {
    pub tau: u8,
    pub d: u8,
    pub byte: u8,
}

/// qthePack: h = fnv1a64(token); tau = (h>>6)&3; d = h&63.
pub fn qthe_pack(token: &str) -> Pack {
    let h = fnv1a64(token);
    let tau = ((h >> 6) & 3) as u8;
    let d = (h & 63) as u8;
    Pack {
        tau,
        d,
        byte: (tau << 6) | d,
    }
}

pub fn qthe_unpack(byte: u8) -> (u8, u8) {
    (byte >> 6, byte & 63)
}

#[derive(Clone, Debug)]
pub struct QtheFeat {
    pub yr: i64,
    pub yi: i64,
    pub abstain: Vec<u8>,
}

/// qtheFeatures: integer split channels, recency weights [4,2,1].
pub fn qthe_features(tokens: &[String]) -> QtheFeat {
    let mut yr = 0i64;
    let mut yi = 0i64;
    let mut abstain = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let p = qthe_pack(t);
        let x = if i < QTHE_POSITION_WEIGHTS.len() {
            QTHE_POSITION_WEIGHTS[i]
        } else {
            1
        };
        let r = match p.tau {
            1 => (p.d as i64) * x,
            2 => -(p.d as i64) * x,
            _ => 0,
        };
        let im = if p.tau == 3 { (p.d as i64) * x } else { 0 };
        yr += r;
        yi += im;
        if p.tau == 3 {
            abstain.push(p.d);
        }
    }
    QtheFeat { yr, yi, abstain }
}

/// buildWormhole: 64 slots, per-op counts of training contexts whose window
/// carried an Abstain coordinate d.
pub fn build_wormhole(feat: &[(Vec<u8>, String)]) -> Vec<Vec<(String, u64)>> {
    let mut slots: Vec<crate::canon::OrdMap<u64>> =
        (0..64).map(|_| crate::canon::OrdMap::new()).collect();
    for (abstain, label) in feat {
        for &d in abstain {
            *slots[d as usize].entry(label, || 0) += 1;
        }
    }
    slots
        .into_iter()
        .map(|s| s.iter().map(|(k, v)| (k.clone(), *v)).collect())
        .collect()
}

/// wormholeBlend: normalize summed slot counts over OPS; None when empty.
pub fn wormhole_blend(
    slots: &[Vec<(String, u64)>],
    abstain: &[u8],
    ops: &[&str; 7],
) -> Option<[f64; 7]> {
    let mut out = [0.0f64; 7];
    let mut total = 0.0f64;
    for &d in abstain {
        for (oi, op) in ops.iter().enumerate() {
            let c = slots[d as usize]
                .iter()
                .find(|(k, _)| k == op)
                .map(|(_, v)| *v)
                .unwrap_or(0);
            out[oi] += c as f64;
            total += c as f64;
        }
    }
    if total == 0.0 {
        return None;
    }
    let mut res = [0.0f64; 7];
    for i in 0..7 {
        res[i] = out[i] / total;
    }
    Some(res)
}

/// hashFeatures: unigram + bigram signed hashing into HB bins, L2-normalised
/// (norm order = index order; `|| 1` zero-guard; division by scalar).
pub fn hash_features(tokens: &[String]) -> Vec<f64> {
    let mut v = vec![0.0f64; HB];
    let mut grams: Vec<String> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        grams.push(t.clone());
        if i + 1 < tokens.len() {
            grams.push(format!("{}{}{}", t, BIGRAM, tokens[i + 1]));
        }
    }
    for g in &grams {
        let h = (fnv1a64(g) % HB as u64) as usize;
        let sign = if (fnv1a64(&format!("#{}", g)) & 1) == 0 {
            1.0
        } else {
            -1.0
        };
        v[h] += sign;
    }
    let mut nrm = 0.0f64;
    for x in v.iter() {
        nrm += x * x;
    }
    nrm = nrm.sqrt();
    if nrm == 0.0 {
        nrm = 1.0;
    }
    for x in v.iter_mut() {
        *x /= nrm;
    }
    v
}

/// Nonzero sparse view (JS skips x[i] === 0 everywhere; keep that identity).
pub fn sparse_nz(v: &[f64]) -> Vec<(usize, f64)> {
    v.iter()
        .enumerate()
        .filter(|(_, x)| **x != 0.0)
        .map(|(i, x)| (i, *x))
        .collect()
}
