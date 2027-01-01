// bench.rs — PREREGISTERED Lane B benches, Rust side (same protocol as
// rust/js/bench_js.mjs: warmup 3, measure 11, median ms). Run:
//   cargo test --release --test bench -- --nocapture
#![forbid(unsafe_code)]
use jev_garden::adapter::{load_ledger, make_samples, split_ledgers};
use jev_garden::canon::Value;
use jev_garden::features::hash_features;
use jev_garden::field::Rhizome;
use jev_garden::heads::train_hash;
use jev_garden::serve::{judge, judge_walk_parallel, load_weave, WalkItem};
use jev_garden::weaver::{compile_weave_v2, grow};
use std::time::Instant;

fn qdir() -> String {
    std::env::var("QCELLS_DIR").unwrap_or_else(|_| {
        format!(
            "{}/../../quilt-qcells/receipts/ledgers",
            env!("CARGO_MANIFEST_DIR")
        )
    })
}

fn med(ts: &mut Vec<f64>) -> f64 {
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let m = ts.len() / 2;
    if ts.len() % 2 == 1 {
        ts[m]
    } else {
        (ts[m - 1] + ts[m]) / 2.0
    }
}

fn bench(name: &str, mut f: impl FnMut()) {
    for _ in 0..3 {
        f();
    }
    let mut ts = Vec::new();
    for _ in 0..11 {
        let t = Instant::now();
        f();
        ts.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("{}\t{:.2}", name, med(&mut ts));
}

#[test]
#[ignore = "run with --release -- --nocapture"]
fn benches() {
    let dir = qdir();
    let sp = split_ledgers(&dir).unwrap();
    let train: Vec<_> = sp
        .train
        .iter()
        .flat_map(|f| make_samples(&load_ledger(&dir, f).unwrap()))
        .collect();
    let eval: Vec<_> = sp
        .eval
        .iter()
        .flat_map(|f| make_samples(&load_ledger(&dir, f).unwrap()))
        .collect();
    bench("B1 trainHash", || {
        let _m = train_hash(&train);
    });
    bench("B2 journalAppend", || {
        let mut rz = Rhizome::new();
        for i in 0..100_000u32 {
            rz.deform(
                &format!("ctx/{}|{}", i % 7919, i),
                (i % 17) as f64 / 16.0,
                0.0,
                "bench",
            );
        }
        assert_eq!(rz.journal.len(), 100_000);
    });
    {
        let mut rz = Rhizome::new();
        grow(&mut rz, &train);
        let (artifact, _sha, _sm) = compile_weave_v2(&rz, &train, &eval, 2.0, "bench");
        let loaded = load_weave(&artifact).unwrap();
        let questions = vec![
            (
                "q1".to_string(),
                jev_garden::canon::json_parse(
                    "{\"type\":\"choice\",\"criteria\":{\"opcode\":true}}",
                )
                .unwrap(),
            ),
            (
                "q2".to_string(),
                jev_garden::canon::json_parse("{\"type\":\"noul\"}").unwrap(),
            ),
        ];
        let mut walk: Vec<WalkItem> = Vec::new();
        for f in sp.all.iter() {
            let rows: Vec<Value> = load_ledger(&dir, f).unwrap();
            let s = make_samples(&rows);
            let mut seen = 0usize;
            for (i, row) in rows.iter().enumerate() {
                let op = row.get("op").and_then(|v| v.as_str()).unwrap_or("");
                if jev_garden::field::op_index(op).is_none() {
                    continue;
                }
                let _ = &s[seen];
                seen += 1;
                walk.push(WalkItem {
                    context: rows[if i >= 3 { i - 3 } else { 0 }..i].to_vec(),
                    questions: questions.clone(),
                    judged: None,
                });
            }
        }
        bench("B3 serveWalk1418", || {
            for it in walk.iter() {
                let _ = judge(&loaded, &it.context, &it.questions, None);
            }
        });
        bench("B3b serveWalk1418-14thread", || {
            let _ = judge_walk_parallel(&loaded, &walk, 14);
        });
    }
    let toks: Vec<String> = ["circuit-boundary/LINK", "gate/BIND/h", "moment/TICK"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    bench("B4 hashFeatures1e5", || {
        for _ in 0..100_000 {
            let _ = hash_features(&toks);
        }
    });
    bench("B5 deformObserve1e5", || {
        let mut rz = Rhizome::new();
        for i in 0..50_000u32 {
            let ctx = format!("c{}", i % 3001);
            rz.deform(&ctx, (i % 11) as f64 / 10.0, 0.0, "bench");
            let op = jev_garden::field::OPS[(i % 7) as usize];
            rz.observe(&ctx, op, "receipt");
        }
    });
}
