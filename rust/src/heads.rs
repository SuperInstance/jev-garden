// heads.rs — vessel heads: qthe prototype growth, hash-arm softmax SGD
// (lr 0.5 / 12 epochs / wd 1e-4 / clip 5, ZERO-init, no RNG), bigram floor,
// ensemble. r6 fires AFTER EVERY EPOCH — the cross-substrate lock; op order
// is identity: NEVER parallelize epochs or samples (QB6 §4.3). Port of
// src/heads.mjs.

use crate::canon::{js_exp, r6};
use crate::features::{
    build_wormhole, hash_features, qthe_features, sparse_nz, wormhole_blend, HB, WORMHOLE_WEIGHT,
};
use crate::field::OPS;

#[derive(Clone, Debug)]
pub struct Sample {
    pub tokens: Vec<String>,
    pub ctx: String,
    pub label: String,
    pub prev_op: Option<String>,
}

// ---------- qthe arm ----------

#[derive(Clone, Debug)]
pub struct Proto {
    pub op: String,
    pub yr: i64,
    pub yi: i64,
    pub n: u64,
}

#[derive(Clone)]
pub struct QtheModel {
    pub prototypes: Vec<Proto>,
    pub wormhole: Vec<Vec<(String, u64)>>,
}

pub fn train_qthe(train: &[Sample]) -> QtheModel {
    let mut protos: Vec<Proto> = Vec::new();
    let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut feat: Vec<(Vec<u8>, String)> = Vec::new();
    for s in train {
        let f = qthe_features(&s.tokens);
        feat.push((f.abstain.clone(), s.label.clone()));
        let k = format!("{}|{}|{}", s.label, f.yr, f.yi);
        if let Some(&i) = by_key.get(&k) {
            protos[i].n += 1;
        } else {
            by_key.insert(k, protos.len());
            protos.push(Proto {
                op: s.label.clone(),
                yr: f.yr,
                yi: f.yi,
                n: 1,
            });
        }
    }
    QtheModel {
        prototypes: protos,
        wormhole: build_wormhole(&feat),
    }
}

#[derive(Clone, Debug)]
pub struct QtheJudge {
    pub probs: [f64; 7],
    pub tie: bool,
}

pub fn judge_qthe(model: &QtheModel, tokens: &[String]) -> QtheJudge {
    let f = qthe_features(tokens);
    let mut scores = [0.0f64; 7];
    for p in &model.prototypes {
        let d = (p.yr - f.yr).abs() + (p.yi - f.yi).abs();
        if let Some(oi) = OPS.iter().position(|o| *o == p.op) {
            scores[oi] += 1.0 / (1.0 + d as f64);
        }
    }
    let mut total = 0.0;
    for s in scores.iter() {
        total += s;
    }
    if total == 0.0 {
        let u = 1.0 / OPS.len() as f64;
        return QtheJudge {
            probs: [u; 7],
            tie: true,
        };
    }
    let mut probs = [0.0f64; 7];
    for (i, v) in probs.iter_mut().enumerate() {
        *v = scores[i] / total;
    }
    if let Some(wb) = wormhole_blend(&model.wormhole, &f.abstain, &OPS) {
        let old = probs;
        for i in 0..7 {
            probs[i] = (1.0 - WORMHOLE_WEIGHT) * old[i] + WORMHOLE_WEIGHT * wb[i];
        }
    }
    QtheJudge { probs, tie: false }
}

// ---------- hash arm: softmax + SGD ----------

pub struct Hyp {
    pub lr: f64,
    pub epochs: usize,
    pub wd: f64,
    pub clip: f64,
}
pub const HYP: Hyp = Hyp {
    lr: 0.5,
    epochs: 12,
    wd: 1e-4,
    clip: 5.0,
};

#[derive(Clone)]
pub struct HashModel {
    pub w: Vec<Vec<f64>>, // [7][HB] (dense; the sparse index mirrors JS zero-skips)
    pub b: Vec<f64>,      // [7]
}

impl std::fmt::Debug for HashModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HashModel")
            .field("classes", &self.w.len())
            .finish_non_exhaustive()
    }
}

/// trainHash — sequential over sealed sample order × epochs. Bit-exactness
/// contract: identical op order to src/heads.mjs; Math.exp is the one libm
/// seam (QB6 §5.2/§6.4) — verified by rust/tests/differential gate exp/weights.
pub fn train_hash(train: &[Sample]) -> HashModel {
    let mut w = vec![vec![0.0f64; HB]; OPS.len()];
    let mut b = vec![0.0f64; OPS.len()];
    let xs: Vec<Vec<(usize, f64)>> = train
        .iter()
        .map(|s| sparse_nz(&hash_features(&s.tokens)))
        .collect();
    let ys: Vec<usize> = train
        .iter()
        .map(|s| OPS.iter().position(|o| *o == s.label).unwrap_or(usize::MAX))
        .collect();
    for _ep in 0..HYP.epochs {
        for n in 0..xs.len() {
            let x = &xs[n];
            let y = ys[n];
            let mut scores = vec![0.0f64; OPS.len()];
            for c in 0..OPS.len() {
                let mut s = b[c];
                let wc = &w[c];
                for &(i, xv) in x.iter() {
                    s += wc[i] * xv;
                }
                scores[c] = s;
            }
            let mxc = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let exps: Vec<f64> = scores.iter().map(|s| js_exp(s - mxc)).collect();
            let z: f64 = exps.iter().fold(0.0f64, |a, c| a + c);
            for c in 0..OPS.len() {
                let g = exps[c] / z - if c == y { 1.0 } else { 0.0 };
                let gc = g.clamp(-HYP.clip, HYP.clip);
                let wc = &mut w[c];
                for &(i, xv) in x.iter() {
                    wc[i] -= HYP.lr * (gc * xv + HYP.wd * wc[i]);
                }
                b[c] -= HYP.lr * gc;
            }
        }
        // epoch quantisation (P-G5): r6 every nonzero weight + all biases
        for c in 0..OPS.len() {
            for x in w[c].iter_mut() {
                if *x != 0.0 {
                    *x = r6(*x);
                }
            }
            b[c] = r6(b[c]);
        }
    }
    HashModel { w, b }
}

pub fn judge_hash(model: &HashModel, tokens: &[String]) -> [f64; 7] {
    let x = sparse_nz(&hash_features(tokens));
    let mut scores = vec![0.0f64; OPS.len()];
    #[allow(clippy::needless_range_loop)]
    for c in 0..OPS.len() {
        let mut s = model.b[c];
        let wc = &model.w[c];
        for &(i, xv) in x.iter() {
            s += wc[i] * xv;
        }
        scores[c] = s;
    }
    let mxc = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let exps: Vec<f64> = scores.iter().map(|s| js_exp(s - mxc)).collect();
    let z: f64 = exps.iter().fold(0.0f64, |a, c| a + c);
    let mut probs = [0.0f64; 7];
    for (i, v) in probs.iter_mut().enumerate() {
        *v = exps[i] / z;
    }
    probs
}

// ---------- bigram floor ----------

#[derive(Clone, Default)]
pub struct BigramModel {
    pub t: crate::canon::OrdMap<Vec<(String, u64)>>,
}

pub fn train_bigram_from_samples(samples: &[Sample]) -> BigramModel {
    let mut m = BigramModel::default();
    for s in samples {
        // JS Map key = s.prevOp; undefined stringifies to "undefined".
        let key = s.prev_op.clone().unwrap_or_else(|| "undefined".to_string());
        let v = m.t.entry(&key, Vec::new);
        if let Some(e) = v.iter_mut().find(|(o, _)| *o == s.label) {
            e.1 += 1;
        } else {
            v.push((s.label.clone(), 1));
        }
    }
    m
}

pub fn judge_bigram(model: &BigramModel, prev_op: Option<&String>) -> [f64; 7] {
    let key = prev_op.cloned().unwrap_or_else(|| "undefined".to_string());
    let mut out = [0.0f64; 7];
    static EMPTY: Vec<(String, u64)> = Vec::new();
    let m: &Vec<(String, u64)> = model.t.get(&key).unwrap_or(&EMPTY);
    let mut total = 0u64;
    for o in OPS.iter() {
        total += m.iter().find(|(k, _)| k == o).map(|(_, c)| *c).unwrap_or(0);
    }
    for (i, o) in OPS.iter().enumerate() {
        out[i] = if total == 0 {
            1.0 / OPS.len() as f64
        } else {
            (m.iter().find(|(k, _)| k == o).map(|(_, c)| *c).unwrap_or(0)) as f64 / total as f64
        };
    }
    out
}

// ---------- ensemble / argmax ----------

pub const ENS_LAMBDA: f64 = 0.5;

pub fn ensemble(ph: &[f64; 7], pr: &[f64; 7], lambda: f64) -> [f64; 7] {
    let mut out = [0.0f64; 7];
    for i in 0..7 {
        out[i] = lambda * ph[i] + (1.0 - lambda) * pr[i];
    }
    out
}

/// argmax over the probs object (OPS insertion order); strict `>`; bv from -1.
pub fn argmax(probs: &[f64; 7]) -> (usize, f64) {
    let mut best: Option<usize> = None;
    let mut bv = -1.0f64;
    for (i, v) in probs.iter().enumerate() {
        if *v > bv {
            bv = *v;
            best = Some(i);
        }
    }
    (best.unwrap_or(0), bv)
}

pub fn top1(probs: &[f64; 7], truth: &str) -> bool {
    let (i, _) = argmax(probs);
    OPS[i] == truth
}
