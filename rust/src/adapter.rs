// adapter.rs — std::fs port of adapters/qcells.mjs (QB6 §5.2: adapter IO may
// be Rust std::fs). Sealed split rule, ledger loading, sample building, and
// the impact-sensitive anomaly injector over the LCG stream. teacher.mjs
// (network) STAYS JS — out of scope by design.

use crate::canon::{js_round, json_parse, Lcg, Value};
use crate::features::{context_str, context_tokens};
use crate::field::{op_index, OPS};
use crate::heads::Sample;

pub const QCELLS_DIR_DEFAULT: &str = "../quilt-qcells/receipts/ledgers";

#[derive(Debug)]
pub struct Split {
    pub train: Vec<String>,
    pub eval: Vec<String>,
    pub all: Vec<String>,
}

/// splitLedgers: *.jsonl entries, byte-order sorted; first 12 train, rest eval.
pub fn split_ledgers(dir: &str) -> std::io::Result<Split> {
    let mut files: Vec<String> = Vec::new();
    for ent in std::fs::read_dir(dir)? {
        let p = ent?.file_name().to_string_lossy().to_string();
        if p.ends_with(".jsonl") {
            files.push(p);
        }
    }
    files.sort(); // Rust String Ord == UTF-16 order for ASCII names
    Ok(Split {
        train: files[..std::cmp::min(12, files.len())].to_vec(),
        eval: files[std::cmp::min(12, files.len())..].to_vec(),
        all: files,
    })
}

pub fn load_ledger(dir: &str, file: &str) -> std::io::Result<Vec<Value>> {
    let path = format!("{}/{}", dir, file);
    let txt = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for line in txt.split('\n') {
        if !line.trim().is_empty() {
            match json_parse(line) {
                Ok(v) => out.push(v),
                Err(e) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
            }
        }
    }
    Ok(out)
}

/// makeSamples: target = row.op ∈ OPS; context = previous K rows' tokens.
pub fn make_samples(rows: &[Value]) -> Vec<Sample> {
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let op = row
            .get("op")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if op_index(&op).is_none() {
            continue;
        }
        let tokens = context_tokens(rows, i);
        out.push(Sample {
            ctx: context_str(rows, i),
            label: op,
            prev_op: Some(if i > 0 {
                rows[i - 1]
                    .get("op")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            } else {
                "\u{2400}".to_string()
            }),
            tokens,
        });
    }
    out
}

/// injectAnomalies (adapters/qcells.mjs). Deep-copies rows (args cloned),
/// injects up to nInject DISTINCT candidate rows; family roll all = int(4).
pub fn inject_anomalies(rows: &[Value], rng: &mut Lcg, rate: f64) -> (Vec<Value>, Vec<bool>) {
    let mut out: Vec<Value> = Vec::with_capacity(rows.len());
    for r in rows {
        let mut c = r.clone();
        if let Value::Obj(entries) = &mut c {
            // Value::clone above is already a deep clone (mirrors the JS
            // JSON.parse(JSON.stringify(args ?? {})) round trip); only a
            // missing args key is appended (spread semantics).
            if !entries.iter().any(|(k, _)| k == "args") {
                entries.push(("args".into(), Value::Obj(Vec::new())));
            }
        }
        out.push(c);
    }
    let mut flags = vec![false; out.len()];
    let mut candidates: Vec<usize> = Vec::new();
    for (i, r) in out.iter().enumerate().skip(1) {
        let kind = r.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        if kind == "gate" || kind == "readout" || kind == "moment" {
            candidates.push(i);
        }
    }
    let nraw = js_round(candidates.len() as f64 * rate);
    let n_inject = if nraw < 1.0 { 1i64 } else { nraw as i64 }; // Math.max(1, Math.round(..))
    let mut chosen: Vec<usize> = Vec::new();
    let mut guard = 0i64;
    while (chosen.len() as i64) < n_inject && guard < 1000 {
        guard += 1;
        let i = candidates[rng.int(candidates.len() as i64) as usize];
        if chosen.contains(&i) {
            continue;
        }
        chosen.push(i);
        flags[i] = true;
        let roll = rng.int(4);
        let r = &mut out[i];
        let op = r
            .get("op")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        match roll {
            0 => {
                let new = if op == "BIND" { "EFFECT" } else { "BIND" };
                r.set("op", Value::Str(new.to_string()));
            }
            1 => {
                let seq = r.get("seq").and_then(|v| v.as_f64()).unwrap_or(0.0);
                r.set("seq", Value::Num(seq + 1.0));
            }
            2 => {
                let h = format!("{:x}", rng.int(1000000));
                r.set("prev", Value::Str(format!("forged{}", h)));
            }
            _ => {
                let aop = r
                    .get("args")
                    .and_then(|a| a.get("op"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if aop == "h" {
                    if let Value::Obj(entries) = r.get_mut("args").unwrap() {
                        if let Some((_, v)) = entries.iter_mut().find(|(k, _)| k == "op") {
                            *v = Value::Str("cx".into());
                        }
                    }
                } else if aop == "cx" {
                    if let Value::Obj(entries) = r.get_mut("args").unwrap() {
                        if let Some((_, v)) = entries.iter_mut().find(|(k, _)| k == "op") {
                            *v = Value::Str("h".into());
                        }
                    }
                } else {
                    r.get_mut("args").unwrap().set("corrupt", Value::Bool(true));
                }
            }
        }
    }
    (out, flags)
}

/// rowSurprise-style helpers are out of gate scope (e_g1 stays JS-oracled);
/// OPS re-export for callers.
pub fn ops() -> &'static [&'static str; 7] {
    &OPS
}
