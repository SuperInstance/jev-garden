// weaver.rs — the cambium: grow, evaluateArms, promotion gate, weave-v1 and
// weave-v2 artifact compilation (src/weaver.mjs). artifact_sha256 =
// sha256(canonicalJSON(artifact EXCLUDING the sha field)) — the JS
// assignment evaluates the RHS before the property exists.

use crate::canon::{canonical_json, r6, sha256_hex_str, Value};
use crate::field::{Rhizome, OPS};
use crate::heads::{
    judge_bigram, judge_hash, judge_qthe, top1, train_bigram_from_samples, train_hash, train_qthe,
    HashModel, QtheModel, Sample,
};
use crate::sensetable::SenseTablePrior;

pub fn grow(rz: &mut Rhizome, samples: &[Sample]) {
    for s in samples {
        rz.deform(&s.ctx, 0.0, 0.0, "stream");
        rz.observe(&s.ctx, &s.label, "receipt");
    }
}

/// JS toFixed(4) surrogate for gate reason strings (exact-binary rounding).
pub fn fixed4(x: f64) -> String {
    format!("{:.4}", x)
}

pub struct EvalMetrics {
    pub hits: [f64; 5], // bigram, qthe, hash, field, ens
}

impl EvalMetrics {
    pub fn get(&self, name: &str) -> f64 {
        match name {
            "bigram" => self.hits[0],
            "qthe" => self.hits[1],
            "hash" => self.hits[2],
            "field" => self.hits[3],
            _ => self.hits[4],
        }
    }
    pub fn names() -> [&'static str; 5] {
        ["bigram", "qthe", "hash", "field", "ens"]
    }
}

pub fn evaluate_arms(
    bigram: &crate::heads::BigramModel,
    qthe: &QtheModel,
    hash: &HashModel,
    rz: &Rhizome,
    samples: &[Sample],
) -> EvalMetrics {
    let mut hit = [0u64; 5];
    for s in samples {
        let pb = judge_bigram(bigram, s.prev_op.as_ref());
        let pq = judge_qthe(qthe, &s.tokens).probs;
        let ph = judge_hash(hash, &s.tokens);
        let pf = rz.prior(&s.ctx, 2.0);
        let pe = ensemble(ph, pf);
        if top1(&pb, &s.label) {
            hit[0] += 1;
        }
        if top1(&pq, &s.label) {
            hit[1] += 1;
        }
        if top1(&ph, &s.label) {
            hit[2] += 1;
        }
        if top1(&pf, &s.label) {
            hit[3] += 1;
        }
        if top1(&pe, &s.label) {
            hit[4] += 1;
        }
    }
    let n = if samples.is_empty() {
        1.0
    } else {
        samples.len() as f64
    };
    EvalMetrics {
        hits: hit.map(|h| h as f64 / n),
    }
}

fn ensemble(ph: [f64; 7], pf: [f64; 7]) -> [f64; 7] {
    let mut o = [0.0f64; 7];
    for i in 0..7 {
        o[i] = 0.5 * ph[i] + 0.5 * pf[i];
    }
    o
}

/// promotion gate: PROMOTE / REVIEW / DISCARD (weaver.mjs).
pub fn promotion_gate(ch: &EvalMetrics, inc: Option<&EvalMetrics>) -> (String, String) {
    let Some(inc) = inc else {
        return ("PROMOTE".to_string(), "first weave".to_string());
    };
    let mut worst = 0.0f64;
    for k in ["hash", "ens"] {
        let gain = ch.get(k) - inc.get(k);
        if gain < -0.05 {
            return (
                "DISCARD".to_string(),
                format!("{} degrades by {} > 0.05", k, fixed4(-gain)),
            );
        }
        if gain > worst {
            worst = gain;
        }
    }
    if worst >= 0.02 {
        return (
            "PROMOTE".to_string(),
            format!("gain {} >= 0.02", fixed4(worst)),
        );
    }
    (
        "REVIEW".to_string(),
        format!("max gain {} in [ -0.05, 0.02 )", fixed4(worst)),
    )
}

pub struct WeaveOut {
    pub artifact: Value,
    pub artifact_sha: String,
    pub gate: (String, String),
    pub eval_metrics: EvalMetrics,
}

/// Sparse r6 W rows + r6 b (the artifact arm shape).
pub fn hash_arm_value(m: &HashModel) -> Value {
    let w = Value::Arr(
        m.w.iter()
            .map(|row| {
                Value::Obj(
                    row.iter()
                        .enumerate()
                        .filter(|(_, x)| **x != 0.0)
                        .map(|(i, x)| (i.to_string(), Value::Num(r6(*x))))
                        .collect(),
                )
            })
            .collect(),
    );
    let b = Value::Arr(m.b.iter().map(|x| Value::Num(r6(*x))).collect());
    Value::Obj(vec![("W".into(), w), ("b".into(), b)])
}

pub fn qthe_arm_value(m: &QtheModel) -> Value {
    let protos = Value::Arr(
        m.prototypes
            .iter()
            .map(|p| {
                Value::Obj(vec![
                    ("op".into(), Value::Str(p.op.clone())),
                    ("yR".into(), Value::Num(p.yr as f64)),
                    ("yI".into(), Value::Num(p.yi as f64)),
                    ("n".into(), Value::Num(p.n as f64)),
                ])
            })
            .collect(),
    );
    let wh = Value::Arr(
        m.wormhole
            .iter()
            .map(|slot| {
                Value::Obj(
                    slot.iter()
                        .map(|(k, v)| (k.clone(), Value::Num(*v as f64)))
                        .collect(),
                )
            })
            .collect(),
    );
    Value::Obj(vec![("prototypes".into(), protos), ("wormhole".into(), wh)])
}

fn hyper(v2: bool) -> Value {
    let mut e = vec![
        ("lr".into(), Value::Num(0.5)),
        ("epochs".into(), Value::Num(12.0)),
        ("wd".into(), Value::Num(1e-4)),
        ("clip".into(), Value::Num(5.0)),
        ("K".into(), Value::Num(3.0)),
        ("HB".into(), Value::Num(2048.0)),
        ("ens_lambda".into(), Value::Num(0.5)),
        ("wormhole_weight".into(), Value::Num(0.3)),
    ];
    if v2 {
        e.push((
            "ens3".into(),
            Value::Obj(vec![
                ("wh".into(), Value::Num(0.4)),
                ("wq".into(), Value::Num(0.4)),
                ("wf".into(), Value::Num(0.2)),
            ]),
        ));
    }
    Value::Obj(e)
}

/// compileWeave (weave-v1). incumbent = prior artifact evalMetrics or None.
pub fn compile_weave(
    rz: &Rhizome,
    train: &[Sample],
    eval: &[Sample],
    incumbent: Option<EvalMetrics>,
    weave_index: f64,
    notes: &str,
) -> WeaveOut {
    let qthe_m = train_qthe(train);
    let hash_m = train_hash(train);
    let bigram_m = train_bigram_from_samples(train);
    let eval_metrics = evaluate_arms(&bigram_m, &qthe_m, &hash_m, rz, eval);
    let gate = promotion_gate(&eval_metrics, incumbent.as_ref());
    let artifact = Value::Obj(vec![
        ("schema".into(), Value::Str("jev-garden/weave-v1".into())),
        ("index".into(), Value::Num(weave_index)),
        ("journal_tip".into(), Value::Str(rz.journal_tip())),
        ("journal_len".into(), Value::Num(rz.journal.len() as f64)),
        ("hyper".into(), hyper(false)),
        (
            "arms".into(),
            Value::Obj(vec![
                ("hash".into(), hash_arm_value(&hash_m)),
                ("qthe".into(), qthe_arm_value(&qthe_m)),
            ]),
        ),
        (
            "evalMetrics".into(),
            Value::Obj(
                EvalMetrics::names()
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.to_string(), Value::Num(r6(eval_metrics.hits[i]))))
                    .collect(),
            ),
        ),
        (
            "gate".into(),
            Value::Obj(vec![
                ("verdict".into(), Value::Str(gate.0.clone())),
                ("reason".into(), Value::Str(gate.1.clone())),
            ]),
        ),
        ("notes".into(), Value::Str(notes.to_string())),
    ]);
    let sha = sha256_hex_str(&canonical_json(&artifact));
    let mut art = artifact;
    art.set("artifact_sha256", Value::Str(sha.clone()));
    WeaveOut {
        artifact: art,
        artifact_sha: sha,
        gate,
        eval_metrics,
    }
}

/// evaluateServeArms (v2): hash / qthe / ens2 / ens3 on eval samples.
pub fn evaluate_serve_arms(
    hash: &HashModel,
    qthe: &QtheModel,
    table: &SenseTablePrior,
    samples: &[Sample],
) -> [f64; 4] {
    let mut hit = [0u64; 4];
    for s in samples {
        let ph = judge_hash(hash, &s.tokens);
        let pq = judge_qthe(qthe, &s.tokens).probs;
        let pf = table.prior(&s.ctx, 2.0);
        let mut pe2 = [0.0f64; 7];
        let mut pe3 = [0.0f64; 7];
        for i in 0..7 {
            pe2[i] = 0.5 * ph[i] + 0.5 * pq[i];
            pe3[i] = 0.4 * ph[i] + 0.4 * pq[i] + 0.2 * pf[i];
        }
        if top1(&ph, &s.label) {
            hit[0] += 1;
        }
        if top1(&pq, &s.label) {
            hit[1] += 1;
        }
        if top1(&pe2, &s.label) {
            hit[2] += 1;
        }
        if top1(&pe3, &s.label) {
            hit[3] += 1;
        }
    }
    let n = if samples.is_empty() {
        1.0
    } else {
        samples.len() as f64
    };
    hit.map(|h| h as f64 / n)
}

/// compileWeaveV2 (weave-v2, A7): arms hash/qthe byte-identical to v1 law +
/// arms.field = rhizome.senseTable(); serveMetrics; no gate.
pub fn compile_weave_v2(
    rz: &Rhizome,
    train: &[Sample],
    eval: &[Sample],
    weave_index: f64,
    notes: &str,
) -> (Value, String, [f64; 4]) {
    let qthe_m = train_qthe(train);
    let hash_m = train_hash(train);
    let sense_table = rz.sense_table();
    let st = SenseTablePrior::from_value(&sense_table);
    let serve_metrics = evaluate_serve_arms(&hash_m, &qthe_m, &st, eval);
    let artifact = Value::Obj(vec![
        ("schema".into(), Value::Str("jev-garden/weave-v2".into())),
        ("index".into(), Value::Num(weave_index)),
        ("journal_tip".into(), Value::Str(rz.journal_tip())),
        ("journal_len".into(), Value::Num(rz.journal.len() as f64)),
        ("hyper".into(), hyper(true)),
        (
            "arms".into(),
            Value::Obj(vec![
                ("hash".into(), hash_arm_value(&hash_m)),
                ("qthe".into(), qthe_arm_value(&qthe_m)),
                ("field".into(), sense_table),
            ]),
        ),
        (
            "serveMetrics".into(),
            Value::Obj(
                ["hash", "qthe", "ens2", "ens3"]
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.to_string(), Value::Num(r6(serve_metrics[i]))))
                    .collect(),
            ),
        ),
        ("notes".into(), Value::Str(notes.to_string())),
    ]);
    let sha = sha256_hex_str(&canonical_json(&artifact));
    let mut art = artifact;
    art.set("artifact_sha256", Value::Str(sha.clone()));
    (art, sha, serve_metrics)
}

/// OPS helper re-export for callers that only import weaver.
pub fn ops() -> &'static [&'static str; 7] {
    &OPS
}

/// weave-core (P-G5 shape): micro-unit hash arm + optional field.
pub fn weave_core_json(
    hash: &HashModel,
    rz: &Rhizome,
    v2: bool,
    include_field: bool,
    index: f64,
) -> String {
    let w = Value::Arr(
        hash.w
            .iter()
            .map(|row| {
                Value::Obj(
                    row.iter()
                        .enumerate()
                        .filter(|(_, x)| **x != 0.0)
                        .map(|(i, x)| (i.to_string(), Value::Num(crate::canon::js_round(*x * 1e6))))
                        .collect(),
                )
            })
            .collect(),
    );
    let b = Value::Arr(
        hash.b
            .iter()
            .map(|x| Value::Num(crate::canon::js_round(*x * 1e6)))
            .collect(),
    );
    let mut arms = vec![(
        "hash".into(),
        Value::Obj(vec![("W".into(), w), ("b".into(), b)]),
    )];
    if include_field {
        arms.push(("field".into(), rz.sense_table()));
    }
    let core = Value::Obj(vec![
        (
            "schema".into(),
            Value::Str(
                if v2 {
                    "jev-garden/weave-core-v2"
                } else {
                    "jev-garden/weave-core-v1"
                }
                .to_string(),
            ),
        ),
        ("index".into(), Value::Num(index)),
        ("journal_tip".into(), Value::Str(rz.journal_tip())),
        ("journal_len".into(), Value::Num(rz.journal.len() as f64)),
        ("hyper".into(), hyper(v2)),
        ("arms".into(), Value::Obj(arms)),
    ]);
    canonical_json(&core)
}
