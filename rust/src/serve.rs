// serve.rs — the Judge: systemone wire, weave-v1/v2 law, registered A7–A13
// opt-in branches, and the A13 escalation-budget organ (src/serve.mjs).
// The default v1 judge is PURE: walk-level fan-out across cores via
// std::thread::scope with index-order concatenation is legal (QB6 §4.3).

use crate::canon::{js_number, json_stringify, Value};
use crate::features::context_tokens;
use crate::field::{op_index, OPS};
use crate::heads::{argmax, ensemble, judge_hash, judge_qthe, HashModel, QtheModel};
use crate::sensetable::SenseTablePrior;

pub const ESCALATE_BELOW: f64 = 0.55; // sealed

pub struct Loaded {
    pub schema: String,
    pub index: f64,
    pub hash: HashModel,
    pub qthe: QtheModel,
    pub field: Option<SenseTablePrior>,
    // A7 ens3 flags
    pub serve_with_field: bool,
    pub hardness_gate: bool,
    pub ens3: (f64, f64, f64), // wh, wq, wf
    // A9/A10/A12 flags
    pub fresh: bool,
    pub fresh_everywhere: bool,
    pub fresh_aware: bool,
    // A13 cap (undefined unless pre-registered)
    pub escalate_budget_cap: Option<f64>,
}

#[derive(Debug)]
pub struct LoadError(pub String);

/// loadWeave: parse + rebuild the arms from a weave-v1/v2 artifact value.
pub fn load_weave(artifact: &Value) -> Result<Loaded, LoadError> {
    let schema = artifact
        .get("schema")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if schema != "jev-garden/weave-v1" && schema != "jev-garden/weave-v2" {
        return Err(LoadError(format!(
            "refuse: unknown weave schema {}",
            schema
        )));
    }
    let index = artifact
        .get("index")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let hash_v = artifact
        .get("arms")
        .and_then(|a| a.get("hash"))
        .ok_or(LoadError("no hash arm".into()))?;
    let mut w: Vec<Vec<f64>> = Vec::new();
    if let Value::Arr(rows) = hash_v.get("W").ok_or(LoadError("no W".into()))? {
        for sparse in rows {
            let mut col = vec![0.0f64; crate::features::HB];
            if let Value::Obj(entries) = sparse {
                for (k, v) in entries {
                    if let Ok(i) = k.parse::<usize>() {
                        col[i] = v.as_f64().unwrap_or(0.0);
                    }
                }
            }
            w.push(col);
        }
    }
    let mut b = vec![0.0f64; OPS.len()];
    if let Value::Arr(bb) = hash_v.get("b").cloned().unwrap_or(Value::Arr(vec![])) {
        for (i, v) in bb.iter().enumerate() {
            if i < b.len() {
                b[i] = v.as_f64().unwrap_or(0.0);
            }
        }
    }
    let qthe_v = artifact
        .get("arms")
        .and_then(|a| a.get("qthe"))
        .ok_or(LoadError("no qthe arm".into()))?;
    let mut prototypes = Vec::new();
    if let Value::Arr(ps) = qthe_v
        .get("prototypes")
        .cloned()
        .unwrap_or(Value::Arr(vec![]))
    {
        for p in ps {
            prototypes.push(crate::heads::Proto {
                op: p
                    .get("op")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                yr: p.get("yR").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64,
                yi: p.get("yI").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64,
                n: p.get("n").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64,
            });
        }
    }
    let mut wormhole: Vec<Vec<(String, u64)>> = Vec::new();
    if let Value::Arr(slots) = qthe_v
        .get("wormhole")
        .cloned()
        .unwrap_or(Value::Arr(vec![]))
    {
        for s in slots {
            let mut v = Vec::new();
            if let Value::Obj(entries) = s {
                for (k, c) in entries {
                    v.push((k.clone(), c.as_f64().unwrap_or(0.0) as u64));
                }
            }
            wormhole.push(v);
        }
    }
    let mut loaded = Loaded {
        schema,
        index,
        hash: HashModel { w, b },
        qthe: QtheModel {
            prototypes,
            wormhole,
        },
        field: None,
        serve_with_field: false,
        hardness_gate: false,
        ens3: (0.4, 0.4, 0.2),
        fresh: false,
        fresh_everywhere: false,
        fresh_aware: false,
        escalate_budget_cap: None,
    };
    if loaded.schema == "jev-garden/weave-v2" {
        if let Some(fv) = artifact.get("arms").and_then(|a| a.get("field")) {
            loaded.field = Some(SenseTablePrior::from_value(fv));
        }
        if loaded.field.is_some() {
            let hyper = artifact.get("hyper").cloned().unwrap_or(Value::Null);
            if let Some(e3) = hyper.get("ens3") {
                loaded.ens3 = (
                    e3.get("wh").and_then(|v| v.as_f64()).unwrap_or(0.4),
                    e3.get("wq").and_then(|v| v.as_f64()).unwrap_or(0.4),
                    e3.get("wf").and_then(|v| v.as_f64()).unwrap_or(0.2),
                );
                loaded.serve_with_field =
                    e3.get("serve_with_field").and_then(|v| v.as_bool()) == Some(true);
                loaded.hardness_gate =
                    e3.get("hardness_gate").and_then(|v| v.as_bool()) == Some(true);
            }
            if let Some(fr) = hyper.get("fresh") {
                loaded.fresh = fr.get("serve_with_fresh").and_then(|v| v.as_bool()) == Some(true);
                loaded.fresh_everywhere =
                    fr.get("fresh_everywhere").and_then(|v| v.as_bool()) == Some(true);
                loaded.fresh_aware = fr
                    .get("fresh_everywhere_fallback_aware")
                    .and_then(|v| v.as_bool())
                    == Some(true);
            }
            loaded.escalate_budget_cap = hyper
                .get("serve")
                .and_then(|s| s.get("budget"))
                .and_then(|b| b.get("escalate_max_per_walk"))
                .and_then(|v| v.as_f64());
        }
    }
    Ok(loaded)
}

/// One question spec (type + criteria.opcode truthiness preserved from parse).
#[derive(Clone, Copy, Debug)]
pub enum Question {
    Choice,
    Noul,
    Score,
    Skipped,
}

pub fn question_from(q: &Value) -> Question {
    match q.get("type").and_then(|v| v.as_str()) {
        Some("choice") => {
            let op = q
                .get("criteria")
                .and_then(|c| c.get("opcode"))
                .map(|v| v.truthy())
                == Some(true);
            if op {
                Question::Choice
            } else {
                Question::Skipped
            }
        }
        Some("noul") => Question::Noul,
        Some("score") => Question::Score,
        _ => Question::Skipped,
    }
}

/// probs -> {op: value} object in OPS insertion order (JS fromEntries order).
pub fn probs_obj(probs: &[f64; 7]) -> Value {
    Value::Obj(
        OPS.iter()
            .enumerate()
            .map(|(i, o)| (o.to_string(), Value::Num(probs[i])))
            .collect(),
    )
}

/// judge(loaded, state, questions, judged) — the wire response VALUE with JS
/// key-insertion order preserved so json_stringify reproduces
/// JSON.stringify byte-for-byte.
pub fn judge(
    loaded: &Loaded,
    state_rows: &[Value],
    questions: &[(String, Value)],
    judged: Option<&Value>,
) -> Value {
    let mut rows: Vec<Value> = state_rows.to_vec();
    if let Some(j) = judged {
        rows.push(j.clone());
    }
    let tokens = context_tokens(&rows, rows.len());
    let ph = judge_hash(&loaded.hash, &tokens);
    let pq = judge_qthe(&loaded.qthe, &tokens).probs;
    let join = tokens.join("|");
    let probs: [f64; 7] = if let Some(f) = &loaded.field {
        if loaded.serve_with_field {
            let pf = f.prior(&join, 2.0);
            let (wh, wq, wf) = loaded.ens3;
            let mut o = [0.0f64; 7];
            for i in 0..7 {
                o[i] = wh * ph[i] + wq * pq[i] + wf * pf[i];
            }
            o
        } else if loaded.fresh_aware {
            if f.has(&join) {
                f.prior_counted(&join)
            } else {
                ensemble(&ph, &pq, 0.5) // the v1 law — A11 fallback repair
            }
        } else if loaded.fresh_everywhere {
            f.prior_counted(&join)
        } else if loaded.fresh {
            let e2 = ensemble(&ph, &pq, 0.5);
            let (_, p) = argmax(&e2);
            if p >= ESCALATE_BELOW {
                e2
            } else {
                f.prior_counted(&join)
            }
        } else if loaded.hardness_gate {
            let e2 = ensemble(&ph, &pq, 0.5);
            let (_ai, ap) = argmax(&e2);
            if ap >= ESCALATE_BELOW {
                e2
            } else {
                let pf = f.prior(&join, 2.0);
                let (wh, wq, wf) = loaded.ens3;
                let mut o = [0.0f64; 7];
                for i in 0..7 {
                    o[i] = wh * ph[i] + wq * pq[i] + wf * pf[i];
                }
                o
            }
        } else {
            ensemble(&ph, &pq, 0.5)
        }
    } else {
        ensemble(&ph, &pq, 0.5)
    };
    let (ti, tp) = argmax(&probs);
    let mut answers = Vec::new();
    for (name, q) in questions {
        let qv = question_from(q);
        match qv {
            Question::Choice => answers.push((
                name.clone(),
                Value::Obj(vec![
                    ("type".into(), Value::Str("choice".into())),
                    ("choice".into(), Value::Str(OPS[ti].into())),
                    ("confidence".into(), Value::Num(tp)),
                    ("probabilities".into(), probs_obj(&probs)),
                ]),
            )),
            Question::Noul => {
                let claimed = judged
                    .and_then(|j| j.get("op"))
                    .and_then(|v| v.as_str())
                    .unwrap_or(OPS[ti]);
                let p = op_index(claimed).map(|i| probs[i]).unwrap_or(0.0);
                answers.push((
                    name.clone(),
                    Value::Obj(vec![
                        ("type".into(), Value::Str("noul".into())),
                        ("noul".into(), Value::Num(p)),
                        ("confidence".into(), Value::Num(tp)),
                        ("probabilities".into(), probs_obj(&probs)),
                    ]),
                ));
            }
            Question::Score => answers.push((
                name.clone(),
                Value::Obj(vec![
                    ("type".into(), Value::Str("score".into())),
                    ("score".into(), Value::Num(1.0 + 4.0 * tp)),
                    ("confidence".into(), Value::Num(tp)),
                    ("probabilities".into(), probs_obj(&probs)),
                ]),
            )),
            Question::Skipped => {}
        }
    }
    let escalate = tp < ESCALATE_BELOW;
    let model = format!("jev-garden/{}@w{}", loaded.schema, js_number(loaded.index));
    Value::Obj(vec![
        ("model".into(), Value::Str(model)),
        ("answers".into(), Value::Obj(answers)),
        ("escalate".into(), Value::Bool(escalate)),
        (
            "usage".into(),
            Value::Obj(vec![
                ("model".into(), Value::Str("garden-local".into())),
                ("tokens".into(), Value::Num(0.0)),
            ]),
        ),
    ])
}

/// The A13 escalation-budget organ (makeEscalationBudget). Fail-closed on
/// non-integer/negative caps.
pub struct EscalationBudget {
    pub cap: f64,
    pub spent: u64,
    pub refused: u64,
    pub reason: Option<String>,
}

pub fn make_escalation_budget(cap: f64) -> Result<EscalationBudget, String> {
    if cap.fract() != 0.0 || cap < 0.0 || !cap.is_finite() {
        return Err(format!(
            "refuse: escalate_max_per_walk must be a non-negative integer, got {}",
            js_number(cap)
        ));
    }
    Ok(EscalationBudget {
        cap,
        spent: 0,
        refused: 0,
        reason: None,
    })
}

impl EscalationBudget {
    pub fn grant(&mut self, escalate_signal: bool) -> bool {
        if !escalate_signal {
            return false; // no signal — the organ is not consulted
        }
        if (self.spent as f64) < self.cap {
            self.spent += 1;
            return true;
        }
        self.refused += 1;
        self.reason = Some("budget_exhausted".to_string());
        false
    }
}

/// QB6 §4.3: default v1 judge fan-out over a walk (pure path). Chunks are
/// concatenated in INDEX ORDER — byte-identical to the sequential loop.
pub fn judge_walk_parallel(loaded: &Loaded, items: &[WalkItem], threads: usize) -> Vec<String> {
    let avail = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let nt = std::cmp::max(
        1,
        std::cmp::min(std::cmp::min(threads, avail), items.len().max(1)),
    );
    let chunk = (items.len() + nt - 1) / nt.max(1);
    let mut out: Vec<String> = Vec::with_capacity(items.len());
    let mut slots: Vec<Vec<String>> = vec![Vec::new(); nt];
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        let mut start = 0usize;
        for _ti in 0..nt {
            let end = std::cmp::min(items.len(), start + chunk);
            let slice = &items[start..end];
            let lref = loaded;
            handles.push(s.spawn(move || {
                slice
                    .iter()
                    .map(|it| {
                        json_stringify(&judge(lref, &it.context, &it.questions, it.judged.as_ref()))
                    })
                    .collect::<Vec<String>>()
            }));
            start = end;
        }
        for (ti, h) in handles.into_iter().enumerate() {
            slots[ti] = h.join().unwrap();
        }
    });
    for part in slots {
        out.extend(part);
    }
    out
}

/// One pure-judge call site (context rows, question list, optional judged row).
pub struct WalkItem {
    pub context: Vec<Value>,
    pub questions: Vec<(String, Value)>,
    pub judged: Option<Value>,
}

pub fn wire_json(v: &Value) -> String {
    json_stringify(v)
}
