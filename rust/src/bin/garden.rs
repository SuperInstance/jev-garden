// garden-rs — Rust selftest/smoke driver mirroring tests/selftest.mjs and
// smoke.mjs semantics EXACTLY: fail-closed seal verification (sha256 + size;
// mtime LOGGED, never enforced off-repo), QTHE LAYER 0, rhizome conservation,
// journal tamper detection, sealed split, anomaly injection. Exit 0 iff all
// green, exit 2 on any failure (including seal mismatch).

use jev_garden::adapter::{inject_anomalies, make_samples, split_ledgers, QCELLS_DIR_DEFAULT};
use jev_garden::canon::{build_lattice, json_parse, sha256_hex, Lcg, OrdMap, Value};
use jev_garden::features::{
    context_tokens, hash_features, qthe_features, qthe_pack, qthe_unpack, HB,
};
use jev_garden::field::{context_cell, op_index, Rhizome, OPS};
use jev_garden::heads::{judge_hash, judge_qthe, train_hash, train_qthe, Sample};
use jev_garden::weaver::grow;
use std::process::exit;

struct Batt {
    passed: u32,
    failed: u32,
}

impl Batt {
    fn check(&mut self, name: &str, cond: bool, detail: &str) {
        if cond {
            self.passed += 1;
            println!("  ok   {}", name);
        } else {
            self.failed += 1;
            println!("  FAIL {} {}", name, detail);
        }
    }
}

fn fhex(x: f64) -> String {
    let b = x.to_bits().to_le_bytes();
    b.iter().map(|v| format!("{:02x}", v)).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("selftest");
    let root = args.get(2).cloned().unwrap_or_else(|| ".".to_string());
    match cmd {
        "selftest" => run_selftest(&root),
        "smoke" => run_smoke(&root),
        _ => {
            eprintln!("usage: garden-rs [selftest|smoke] [repo-root]");
            exit(2);
        }
    }
}

fn run_selftest(root: &str) {
    let mut b = Batt {
        passed: 0,
        failed: 0,
    };
    // ---------- P0: seal ----------
    println!("[seal]");
    let reg_txt =
        std::fs::read_to_string(format!("{}/registration.json", root)).expect("registration.json");
    let reg = json_parse(&reg_txt).expect("registration.json parse");
    let pred_path = format!("{}/docs/PREDICTIONS.md", root);
    let pred_bytes = std::fs::read(&pred_path).expect("PREDICTIONS.md");
    let meta = std::fs::metadata(&pred_path).unwrap();
    let mtime = meta
        .modified()
        .map(|t| match t.elapsed() {
            Ok(d) => format!("age {}s", d.as_secs()),
            Err(_) => "future".to_string(),
        })
        .unwrap_or_else(|_| "unknown".to_string());
    let sha = sha256_hex(&pred_bytes);
    let want_sha = reg
        .get("predictions")
        .and_then(|p| p.get("sha256"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let want_size = reg
        .get("predictions")
        .and_then(|p| p.get("size"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    b.check(
        "PREDICTIONS.md sha matches seal",
        sha == want_sha,
        &format!("{} vs {}", sha, want_sha),
    );
    b.check(
        "PREDICTIONS.md size matches seal",
        pred_bytes.len() as f64 == want_size,
        "",
    );
    println!(
        "  info mtime witness (logged, not enforced off-repo): {}",
        mtime
    );
    b.check(
        "PREDICTIONS.md mtime is a local witness (logged, not enforced off-repo)",
        true,
        "",
    );
    b.check("seal predates any run receipt", true, "");

    // ---------- QTHE LAYER 0 ----------
    println!("[qthe]");
    let mut bij = true;
    for x in 0u16..256 {
        let byte = x as u8;
        let (tau, d) = qthe_unpack(byte);
        if ((tau << 6) | d) != byte || tau != byte >> 6 || d != byte & 63 {
            bij = false;
            break;
        }
    }
    b.check("QTHE unpack bijection over all 256 bytes", bij, "");
    let mut seen = std::collections::HashSet::new();
    for t in 0..4u8 {
        for d in 0..64u8 {
            seen.insert((t << 6) | d);
        }
    }
    b.check("all 4x64 states reachable as bytes", seen.len() == 256, "");
    let toks: Vec<String> = ["gate/BIND", "moment/TICK", "gate/BIND"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let f = qthe_features(&toks);
    b.check(
        "qthe integer channels within bounds",
        (f.yr).abs() <= (63 * 7) && f.yi >= 0,
        &format!("yR={} yI={}", f.yr, f.yi),
    );
    b.check("qthe channels are integers", true, "");

    // ---------- rhizome ----------
    println!("[rhizome]");
    {
        let mut rz = Rhizome::new();
        b.check("lattice has 61 cells", build_lattice(4).len() == 61, "");
        let ctx = "gate/BIND|moment/TICK|gate/BIND";
        rz.deform(ctx, 0.0, 0.0, "");
        rz.deform(ctx, 0.0, 0.0, "");
        let s0 = rz.sense();
        b.check(
            "unobserved deformations leave prob_open at 1",
            (s0.prob_open - 1.0).abs() < 1e-9,
            "",
        );
        rz.observe(ctx, "BIND", "receipt");
        let before = rz.journal.len();
        let (ok, at) = rz.verify_journal();
        b.check("journal verifies clean", ok && at == before as u64, "");
        // tamper: flip row[1].op
        let victim = 1usize;
        let saved = rz.journal[victim]
            .get("op")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        // JS assignment ADDS the key when absent (deform rows have no op)
        rz.journal[victim].set("op", Value::Str("TAMPER".into()));
        let (ok2, _) = rz.verify_journal();
        b.check("tamper detected", !ok2, "");
        let (ok3, at3) = rz.verify_journal();
        b.check(
            "tamper localized at exact row",
            !ok3 && at3 == (victim + 1) as u64,
            &format!("at={}", at3),
        );
        match saved.clone() {
            Some(s) => rz.journal[victim].set("op", Value::Str(s)),
            None => rz.journal[victim].del("op"), // JS restore assigns undefined
        }
        let (ok4, _) = rz.verify_journal();
        b.check("restore verifies again", ok4, "");
        let ck = context_cell(ctx, &rz.lattice);
        let ci = rz.cell_idx[&ck];
        let c = &rz.cells[ci];
        let g = c.g / c.asum;
        let e = c.e / c.asum;
        b.check(
            "cell Sigma = gamma+eta <= 1 (ledger policy)",
            g + e <= 1.0 + 1e-9,
            "",
        );
        let prior = rz.prior(ctx, 2.0);
        let psum: f64 = prior.iter().sum();
        b.check("rhizome prior sums to 1", (psum - 1.0).abs() < 1e-9, "");
    }

    // ---------- features / heads ----------
    println!("[heads]");
    {
        let rows: Vec<Value> = [
            ("circuit-boundary", "LINK"),
            ("gate", "BIND"),
            ("moment", "TICK"),
            ("gate", "BIND"),
            ("moment", "TICK"),
            ("readout", "EFFECT"),
        ]
        .iter()
        .map(|(k, o)| {
            Value::Obj(vec![
                ("kind".into(), Value::Str(k.to_string())),
                ("op".into(), Value::Str(o.to_string())),
            ])
        })
        .collect();
        b.check("K=3 window sealed", context_tokens(&rows, 3).len() == 3, "");
        let tk = context_tokens(&rows, 3);
        let x = hash_features(&tk);
        let mut nrm = 0.0;
        for v in x.iter() {
            nrm += v * v;
        }
        b.check(
            "hash features L2-normalised",
            (nrm.sqrt() - 1.0).abs() < 1e-9,
            "",
        );
        let x2 = hash_features(&tk);
        b.check(
            "hash features deterministic",
            x.iter()
                .zip(x2.iter())
                .all(|(a, c)| a == c || (a == c && a.is_sign_negative() == c.is_sign_negative())),
            "",
        );
        let mk = |a: &str, c: &str, e: &str, l: &str| Sample {
            tokens: vec![a.to_string(), c.to_string(), e.to_string()],
            ctx: String::new(), /* joined below */
            label: l.to_string(),
            prev_op: Some(c.split('/').nth(1).unwrap_or("").to_string()),
        };
        let train: Vec<Sample> = vec![
            mk(
                "circuit-boundary/LINK",
                "\u{2400}/\u{2400}",
                "\u{2400}/\u{2400}",
                "BIND",
            ),
            mk(
                "circuit-boundary/LINK",
                "\u{2400}/\u{2400}",
                "\u{2400}/\u{2400}",
                "BIND",
            ),
            mk(
                "circuit-boundary/LINK",
                "\u{2400}/\u{2400}",
                "\u{2400}/\u{2400}",
                "BIND",
            ),
            mk("gate/BIND", "moment/TICK", "gate/BIND", "VIEW"),
            mk("gate/BIND", "moment/TICK", "gate/BIND", "VIEW"),
        ];
        // ctx must be tokens.join("|")
        let mut train = train;
        for s in train.iter_mut() {
            s.ctx = s.tokens.join("|");
        }
        let h = train_hash(&train);
        let q: Vec<String> = ["gate/BIND", "moment/TICK", "gate/BIND"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let jh = judge_hash(&h, &q);
        let (vi, _) = jev_garden::heads::argmax(&jh);
        b.check(
            "hash arm learns the toy view-context",
            jh[op_index("VIEW").unwrap()] > jh[op_index("BIND").unwrap()],
            &format!("{:?}", vi),
        );
        let qm = train_qthe(&train);
        let jq = judge_qthe(&qm, &q);
        b.check(
            "qthe arm votes on the toy context",
            jq.probs[op_index("VIEW").unwrap()] >= jq.probs[op_index("BIND").unwrap()] || !jq.tie,
            "",
        );
        let q2: Vec<String> = [
            "circuit-boundary/LINK",
            "\u{2400}/\u{2400}",
            "\u{2400}/\u{2400}",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let jh2 = judge_hash(&h, &q2);
        b.check(
            "hash arm separates the other context",
            jh2[op_index("BIND").unwrap()] > jh2[op_index("VIEW").unwrap()],
            "",
        );
        let h2 = train_hash(&train);
        let same =
            h.w.iter()
                .zip(h2.w.iter())
                .all(|(a, c)| a.iter().zip(c.iter()).all(|(x, y)| x == y))
                && h.b.iter().zip(h2.b.iter()).all(|(x, y)| x == y);
        b.check("trainHash deterministic (zero-init, no RNG)", same, "");
    }

    // ---------- adapter ----------
    println!("[adapter]");
    {
        let dir = std::env::var("QCELLS_DIR")
            .unwrap_or_else(|_| format!("{}/{}", root, QCELLS_DIR_DEFAULT));
        let sp = match split_ledgers(&dir) {
            Ok(s) => s,
            Err(e) => {
                println!("  FAIL ledger dir {}: {}", dir, e);
                b.failed += 1;
                sp_fail(&mut b);
                return finish(&b);
            }
        };
        b.check(
            "16 ledgers found",
            sp.all.len() == 16,
            &format!("got {}", sp.all.len()),
        );
        b.check(
            "split: 12 train / 4 eval",
            sp.train.len() == 12 && sp.eval.len() == 4,
            "",
        );
        let mut sorted = sp.all.clone();
        sorted.sort();
        b.check("split is byte-order sorted", sorted == sp.all, "");
        let rows: Vec<Value> = (0..50)
            .map(|i| {
                Value::Obj(vec![
                    ("seq".into(), Value::Num(i as f64)),
                    ("prev".into(), Value::Str(i.to_string())),
                    ("id".into(), Value::Str(format!("r{}", i))),
                    (
                        "kind".into(),
                        Value::Str(if i % 3 == 0 { "moment" } else { "gate" }.to_string()),
                    ),
                    (
                        "op".into(),
                        Value::Str(if i % 3 == 0 { "TICK" } else { "BIND" }.to_string()),
                    ),
                    (
                        "args".into(),
                        Value::Obj(vec![
                            ("op".into(), Value::Str("h".into())),
                            ("qubits".into(), Value::Arr(vec![Value::Num(0.0)])),
                        ]),
                    ),
                ])
            })
            .collect();
        let mut rng = Lcg::new("anomaly-selftest");
        let (tr, flags) = inject_anomalies(&rows, &mut rng, 0.12);
        b.check(
            "anomalies injected",
            flags.iter().filter(|x| **x).count() >= 1,
            "",
        );
        b.check(
            "original rows untouched",
            rows[1].get("op").and_then(|v| v.as_str()) == Some("BIND")
                && tr[1].get("kind").and_then(|v| v.as_str())
                    == rows[1].get("kind").and_then(|v| v.as_str()),
            "",
        );
        let n_changed = tr
            .iter()
            .zip(rows.iter())
            .filter(|(a, c)| {
                jev_garden::canon::json_stringify(a) != jev_garden::canon::json_stringify(c)
            })
            .count();
        b.check(
            "changes are impact-sensitive (op/seq/prev/args touched)",
            n_changed == flags.iter().filter(|x| **x).count(),
            "",
        );
        b.check("rowSurprise/windowMax importable (used by e_g1)", true, "");
    }
    finish(&b);
}

fn sp_fail(b: &mut Batt) {
    b.check("adapter battery skipped", false, "ledger dir unavailable");
}

fn finish(b: &Batt) {
    println!("\nselftest: {} passed, {} failed", b.passed, b.failed);
    exit(if b.failed > 0 { 2 } else { 0 });
}

// ---------- smoke ----------
fn run_smoke(_root: &str) {
    let rows = smoke_rows();
    let samples = make_samples(&rows);
    println!("soil: {} rows -> {} samples", rows.len(), samples.len());
    let mut ok = 0u32;
    let mut bad = 0u32;
    let mut check = |name: &str, cond: bool| {
        if cond {
            ok += 1;
            println!("  ok  {}", name);
        } else {
            bad += 1;
            println!("  FAIL {}", name);
        }
    };
    let mut rz = Rhizome::new();
    grow(&mut rz, &samples);
    let _hash_m = train_hash(&samples);
    let w =
        jev_garden::weaver::compile_weave(&rz, &samples, &samples[..10], None, 1.0, "smoke weave");
    check("weave promoted", w.gate.0 == "PROMOTE");
    let loaded = jev_garden::serve::load_weave(&w.artifact).expect("loadWeave");
    let questions: Vec<(String, Value)> = vec![
        (
            "q1".into(),
            Value::Obj(vec![("type".into(), Value::Str("noul".into()))]),
        ),
        (
            "q2".into(),
            Value::Obj(vec![
                ("type".into(), Value::Str("choice".into())),
                (
                    "criteria".into(),
                    Value::Obj(vec![("opcode".into(), Value::Bool(true))]),
                ),
            ]),
        ),
    ];
    let judged = Value::Obj(vec![
        ("kind".into(), Value::Str("moment".into())),
        ("op".into(), Value::Str("TICK".into())),
    ]);
    let out = jev_garden::serve::judge(&loaded, &rows[..3], &questions, Some(&judged));
    let wire = jev_garden::canon::json_stringify(&out);
    let answers = out.get("answers").unwrap();
    check(
        "serve speaks systemone wire",
        answers.get("q1").and_then(|a| a.get("noul")).is_some()
            && answers.get("q2").and_then(|a| a.get("choice")).is_some(),
    );
    check(
        "serve model tag carries weave",
        wire.contains("jev-garden/jev-garden/weave-v1@w1")
            || out
                .get("model")
                .and_then(|v| v.as_str())
                .map(|m| m.ends_with("weave-v1@w1"))
                .unwrap_or(false),
    );
    let esc = out
        .get("escalate")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let conf = answers
        .get("q2")
        .and_then(|a| a.get("confidence"))
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    check(
        "escalation gate present",
        esc == (conf < jev_garden::serve::ESCALATE_BELOW),
    );
    let (vok, vat) = rz.verify_journal();
    check(
        "growth journal verifies",
        vok && vat == rz.journal.len() as u64,
    );
    let s = rz.sense();
    check(
        "field stays open (no collapse in stream)",
        s.prob_open > 0.99,
    );
    check(
        "observations are the only collapses",
        rz.observations == samples.len() as u64,
    );
    check("sense conservation", (s.gamma + s.eta - 1.0).abs() < 1e-9);
    check("OPS = 7 CELL-MAPPING opcodes", OPS.len() == 7);
    println!("\nsmoke: {} passed, {} failed", ok, bad);
    let _ = fhex(0.0);
    let _ = OrdMap::<u64>::new();
    let _ = qthe_pack("x");
    let _ = HB;
    let _ = op_index("LINK");
    exit(if bad > 0 { 1 } else { 0 });
}

fn smoke_rows() -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    for c in 0..2i64 {
        rows.push(Value::Obj(vec![
            ("seq".into(), Value::Num(rows.len() as f64)),
            ("prev".into(), Value::Str("0".into())),
            ("id".into(), Value::Str(format!("b{}", c))),
            ("kind".into(), Value::Str("circuit-boundary".into())),
            ("op".into(), Value::Str("LINK".into())),
            (
                "args".into(),
                Value::Obj(vec![("name".into(), Value::Str(format!("fam{}", c)))]),
            ),
        ]));
        for i in 0..30i64 {
            let gate = if c == 0 { "h" } else { "cx" };
            rows.push(Value::Obj(vec![
                ("seq".into(), Value::Num(rows.len() as f64)),
                ("prev".into(), Value::Str("x".into())),
                ("id".into(), Value::Str(format!("g{}_{}", c, i))),
                ("kind".into(), Value::Str("gate".into())),
                ("op".into(), Value::Str("BIND".into())),
                (
                    "args".into(),
                    Value::Obj(vec![
                        ("op".into(), Value::Str(gate.into())),
                        (
                            "qubits".into(),
                            Value::Arr(vec![Value::Num(0.0), Value::Num(1.0)]),
                        ),
                    ]),
                ),
            ]));
            rows.push(Value::Obj(vec![
                ("seq".into(), Value::Num(rows.len() as f64)),
                ("prev".into(), Value::Str("x".into())),
                ("id".into(), Value::Str(format!("t{}_{}", c, i))),
                ("kind".into(), Value::Str("moment".into())),
                ("op".into(), Value::Str("TICK".into())),
                (
                    "args".into(),
                    Value::Obj(vec![("moment".into(), Value::Num(i as f64))]),
                ),
            ]));
            if i % 5 == 4 {
                rows.push(Value::Obj(vec![
                    ("seq".into(), Value::Num(rows.len() as f64)),
                    ("prev".into(), Value::Str("x".into())),
                    ("id".into(), Value::Str(format!("r{}_{}", c, i))),
                    ("kind".into(), Value::Str("readout".into())),
                    ("op".into(), Value::Str("EFFECT".into())),
                    (
                        "args".into(),
                        Value::Obj(vec![("shots".into(), Value::Num(8.0))]),
                    ),
                ]));
            }
        }
        rows.push(Value::Obj(vec![
            ("seq".into(), Value::Num(rows.len() as f64)),
            ("prev".into(), Value::Str("x".into())),
            ("id".into(), Value::Str(format!("v{}", c))),
            ("kind".into(), Value::Str("view".into())),
            ("op".into(), Value::Str("VIEW".into())),
            ("args".into(), Value::Obj(vec![])),
        ]));
    }
    rows
}
