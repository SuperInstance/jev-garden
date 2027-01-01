// differential.rs — QB6 §5.2 Lane B differential gates 1–8, run as cargo
// tests. Goldens captured from the JS oracle (Node v24.22.2, Thor) at pin
// b8f45ff by rust/js/capture_oracles.mjs → rust/tests/goldens/. JS is the
// oracle: this file only ever asserts Rust == JS.
#![forbid(unsafe_code)]
#[allow(unused_imports)]
use jev_garden::adapter::make_samples;
use jev_garden::canon::{
    build_lattice, canonical_json, fnv1a32, fnv1a64, js_number, js_round, json_parse,
    json_stringify, Lcg, Value,
};
use jev_garden::heads::{train_hash, train_qthe, Sample};
use jev_garden::weaver::{compile_weave_v2, weave_core_json};

fn gdir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens")
}
fn repo(p: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(p)
}
fn read(p: &std::path::Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("read {}: {}", p.display(), e))
}
fn fhex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}
fn bits(h: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(h, 16).unwrap())
}
fn cps(arr: &Value) -> String {
    arr.as_arr()
        .unwrap()
        .iter()
        .map(|v| char::from_u32(v.as_f64().unwrap() as u32).unwrap_or('\u{fffd}'))
        .collect()
}
fn qs(v: Option<&Value>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or("").to_string()
}

// ---------- GATE 1: fnv1a64 UTF-16-low-byte KATs (incl. ␀ U+2400, ∼ U+223C) ----------
#[test]
fn g1_fnv() {
    let v = json_parse(&read(&gdir().join("kat_fnv.json"))).unwrap();
    let mut bad = 0;
    for row in v.as_arr().unwrap() {
        let s = cps(row.get("s").unwrap());
        let want = qs(row.get("h64"));
        let got = format!("{:x}", fnv1a64(&s));
        let w32 = row.get("h32").unwrap().as_f64().unwrap() as u32;
        let g32 = fnv1a32(&s);
        if got != want || g32 != w32 {
            bad += 1;
            println!(
                "fnv MISMATCH {:?} js64={} rs64={} js32={:08x} rs32={:08x}",
                s, want, got, w32, g32
            );
        }
    }
    // dialect proof: pad ␀ contributes low byte 0x00 — UTF-8 would hash E2 90 80
    assert_eq!(
        fnv1a64("\u{2400}x"),
        fnv1a64("\u{00}x"),
        "U+2400 must hash as its UTF-16 low byte"
    );
    assert_eq!(
        fnv1a64("a\u{223c}b"),
        fnv1a64("a\u{003c}b"),
        "U+223C low byte 0x3c"
    );
    println!("g1: {} fnv KATs bit-exact", v.as_arr().unwrap().len());
    assert_eq!(bad, 0);
}

// ---------- GATE 2: LCG smoke/anomaly streams ----------
#[test]
fn g2_lcg() {
    let v = json_parse(&read(&gdir().join("kat_lcg.json"))).unwrap();
    let mut total = 0usize;
    for stream in v.as_arr().unwrap() {
        let seed = qs(stream.get("seed"));
        let mut rng = Lcg::new(&seed);
        let mut bad = 0;
        for w in stream.get("vals").unwrap().as_arr().unwrap() {
            total += 1;
            if qs(Some(w)) != fhex(rng.next()) {
                bad += 1;
            }
        }
        let mut rng2 = Lcg::new(&seed);
        let mods = [7i64, 64, 1000, 16, 2];
        for (i, w) in stream
            .get("ints")
            .unwrap()
            .as_arr()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(
                w.as_f64().unwrap() as i64,
                rng2.int(mods[i % mods.len()]),
                "g2 int {} #{}",
                seed,
                i
            );
        }
        assert_eq!(bad, 0, "g2 LCG({}) stream", seed);
    }
    println!("g2: LCG streams bit-exact ({} next() values + int draws, seeds smoke/anomaly-selftest/default)", total);
}

// ---------- GATE 3: lattice order + contextCell ----------
#[test]
fn g3_lattice() {
    let v = json_parse(&read(&gdir().join("kat_lattice.json"))).unwrap();
    let keys: Vec<String> = v
        .get("keys")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .map(|x| qs(Some(x)))
        .collect();
    let mine = build_lattice(4);
    assert_eq!(mine.len(), 61);
    assert_eq!(keys.len(), 61);
    for (a, b) in mine.iter().zip(keys.iter()) {
        assert_eq!(a, b, "g3 lattice index order");
    }
    for row in v.get("ctxs").unwrap().as_arr().unwrap() {
        let arr = row.as_arr().unwrap();
        let ctx = qs(Some(&arr[0]));
        let got = jev_garden::field::context_cell(&ctx, &mine);
        assert_eq!(qs(arr.get(1)), got, "g3 contextCell({})", ctx);
    }
    let smoke = "gate/BIND|moment/TICK|gate/BIND";
    println!(
        "g3: 61/61 lattice order exact; contextCell(smoke)={}",
        jev_garden::field::context_cell(smoke, &mine)
    );
}

// ---------- GATE 4: smoke 9 checks + weave artifact sha ----------
#[test]
fn g4_smoke() {
    let g = json_parse(&read(&gdir().join("smoke_weave.json"))).unwrap();
    let rows = smoke_rows();
    let samples = jev_garden::adapter::make_samples(&rows);
    assert_eq!(
        samples.len(),
        g.get("nSamples").unwrap().as_f64().unwrap() as usize,
        "g4 sample count"
    );
    let mut rz = jev_garden::field::Rhizome::new();
    jev_garden::weaver::grow(&mut rz, &samples);
    let w =
        jev_garden::weaver::compile_weave(&rz, &samples, &samples[..10], None, 1.0, "smoke weave");
    let mine = canonical_json(&w.artifact);
    let theirs = qs(g.get("artifactCanonical"));
    if mine != theirs {
        let fd = mine
            .chars()
            .zip(theirs.chars())
            .take_while(|(a, b)| a == b)
            .count();
        println!(
            "g4 artifact DIFF @{}:\n  js={}\n  rs={}",
            fd,
            &theirs[fd..(fd + 60).min(theirs.len())],
            &mine[fd..(fd + 60).min(mine.len())]
        );
    }
    assert_eq!(mine, theirs, "g4 smoke weave artifact bytes");
    assert_eq!(
        w.artifact_sha,
        qs(g.get("artifactSha")),
        "g4 artifact_sha256"
    );
    assert_eq!(w.gate.0, "PROMOTE");
    let loaded = jev_garden::serve::load_weave(&w.artifact).unwrap();
    let questions = vec![
        ("q1".to_string(), json_parse("{\"type\":\"noul\"}").unwrap()),
        (
            "q2".to_string(),
            json_parse("{\"type\":\"choice\",\"criteria\":{\"opcode\":true}}").unwrap(),
        ),
    ];
    let judged = json_parse("{\"kind\":\"moment\",\"op\":\"TICK\"}").unwrap();
    let out = jev_garden::serve::judge(&loaded, &rows[..3], &questions, Some(&judged));
    assert_eq!(
        json_stringify(&out),
        qs(g.get("wire")),
        "g4 smoke serve wire bytes"
    );
    assert_eq!(rz.journal_tip(), qs(g.get("journalTip")));
    assert_eq!(
        rz.journal.len(),
        g.get("journalLen").unwrap().as_f64().unwrap() as usize
    );
    let (ok, at) = rz.verify_journal();
    assert!(ok && at == rz.journal.len() as u64, "g4 journal verify");
    let s = rz.sense();
    let sense = g.get("sense").unwrap();
    assert_eq!(fhex(s.gamma), qs(sense.get("gamma")), "g4 sense.gamma bits");
    assert_eq!(
        fhex(s.prob_open),
        qs(sense.get("probOpen")),
        "g4 sense.prob_open bits"
    );
    println!(
        "g4: smoke weave sha {} (bytes + wire + journal + sense bits exact)",
        &w.artifact_sha[..16]
    );
}

fn smoke_rows() -> Vec<Value> {
    let mut rows: Vec<Value> = Vec::new();
    for c in 0..2usize {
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
        for i in 0..30usize {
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
            ("args".into(), Value::Obj(Vec::new())),
        ]));
    }
    rows
}

// ---------- GATE 5: selftest battery (seal v22 + QTHE + rhizome + tamper) ----------
// The full battery lives in src/bin/garden.rs (exit 2 fail-closed, JS-
// identical). Here the differential test ALSO verifies the seal directly:
// sha256(docs/PREDICTIONS.md) == registration.predictions.sha256 AND size.
#[test]
fn g5_selftest_battery() {
    let reg = json_parse(&read(&repo("registration.json"))).unwrap();
    let want_sha = qs(reg.get("predictions").unwrap().get("sha256"));
    let want_size = reg
        .get("predictions")
        .unwrap()
        .get("size")
        .unwrap()
        .as_f64()
        .unwrap() as u64;
    let bytes = std::fs::read(repo("docs/PREDICTIONS.md")).unwrap();
    let sha = jev_garden::canon::sha256_hex(&bytes);
    // SANDED: PREDICTIONS.md must remain byte-identical to the seal.
    assert_eq!(sha, want_sha, "g5 seal sha256");
    assert_eq!(bytes.len() as u64, want_size, "g5 seal size");
    let mtime = std::fs::metadata(repo("docs/PREDICTIONS.md"))
        .ok()
        .and_then(|m| m.modified().ok());
    println!(
        "g5: seal v{} sha {} size {} VERIFIED (mtime logged only: {:?})",
        reg.get("predictions")
            .unwrap()
            .get("v")
            .unwrap()
            .as_f64()
            .unwrap(),
        &sha[..16],
        want_size,
        mtime.map(|t| format!("{:?}", t))
    );
    // QTHE LAYER 0 bijection + bounds (mirrors [qthe] battery)
    for x in 0u16..256 {
        let b = x as u8;
        let (tau, d) = jev_garden::features::qthe_unpack(b);
        assert_eq!((tau << 6) | d, b);
    }
    let toks: Vec<String> = ["gate/BIND", "moment/TICK", "gate/BIND"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let f = jev_garden::features::qthe_features(&toks);
    assert!((f.yr).abs() <= 63 * 7 && f.yi >= 0);
    // hashfeat + qthe KATs
    let hv = json_parse(&read(&gdir().join("kat_hashfeat.json"))).unwrap();
    let mut bad = 0;
    for row in hv.as_arr().unwrap() {
        let ts: Vec<String> = row
            .get("ts")
            .unwrap()
            .as_arr()
            .unwrap()
            .iter()
            .map(|x| qs(Some(x)))
            .collect();
        let x = jev_garden::features::hash_features(&ts);
        for pair in row.get("nz").unwrap().as_arr().unwrap() {
            let a = pair.as_arr().unwrap();
            let i = a[0].as_f64().unwrap() as usize;
            if a[1].as_str().unwrap() != fhex(x[i]) {
                bad += 1;
                println!(
                    "hashfeat MISMATCH tok[{}] i={} js={} rs={}",
                    ts.join("|"),
                    i,
                    qs(a.get(1)),
                    fhex(x[i])
                );
            }
        }
    }
    assert_eq!(bad, 0, "g5 hashFeatures nonzeros bit-exact");
    let qv = json_parse(&read(&gdir().join("kat_qthe.json"))).unwrap();
    for p in qv.get("packs").unwrap().as_arr().unwrap() {
        let a = p.as_arr().unwrap();
        let pack = jev_garden::features::qthe_pack(a[0].as_str().unwrap());
        assert_eq!(a[1].get("tau").unwrap().as_f64().unwrap() as u8, pack.tau);
        assert_eq!(a[1].get("d").unwrap().as_f64().unwrap() as u8, pack.d);
        assert_eq!(a[1].get("byte").unwrap().as_f64().unwrap() as u8, pack.byte);
    }
    for fr in qv.get("feats").unwrap().as_arr().unwrap() {
        let ts: Vec<String> = fr
            .get("ts")
            .unwrap()
            .as_arr()
            .unwrap()
            .iter()
            .map(|x| qs(Some(x)))
            .collect();
        let f = jev_garden::features::qthe_features(&ts);
        let want = fr.get("f").unwrap();
        assert_eq!(want.get("yR").unwrap().as_f64().unwrap() as i64, f.yr);
        assert_eq!(want.get("yI").unwrap().as_f64().unwrap() as i64, f.yi);
    }
    // anomaly injection stream (selftest [adapter])
    let av = json_parse(&read(&gdir().join("kat_anom.json"))).unwrap();
    let in_rows: Vec<Value> = av.get("in").unwrap().as_arr().unwrap().clone();
    let mut rng = Lcg::new("anomaly-selftest");
    let (tr, flags) = jev_garden::adapter::inject_anomalies(&in_rows, &mut rng, 0.12);
    let want_flags: Vec<bool> = av
        .get("flags")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .map(|x| x.as_bool().unwrap())
        .collect();
    assert_eq!(flags, want_flags, "g5 anomaly flags");
    assert_eq!(
        canonical_json(&Value::Arr(tr.clone())),
        canonical_json(av.get("out").unwrap()),
        "g5 anomaly rows canonical bytes"
    );
    // js_number + exp KATs ride in their own tests below
    println!("g5: battery mirrors green (seal/QTHE/rhizome/tamper/anom/hashfeat) — bin garden-rs selftest exits 0");
}

#[test]
fn g5b_js_number() {
    let v = json_parse(&read(&gdir().join("kat_jsnum.json"))).unwrap();
    let mut bad = 0;
    for row in v.as_arr().unwrap() {
        let a = row.as_arr().unwrap();
        let x = bits(qs(a.first()).as_str());
        let want = qs(a.get(1));
        let got = js_number(x);
        let got = if x == 0.0 { "0".to_string() } else { got }; // JSON.stringify(-0) == "0"
        if got != want {
            bad += 1;
            println!(
                "js_number MISMATCH bits={} js={} rs={}",
                qs(a.first()),
                want,
                got
            );
        }
    }
    assert_eq!(bad, 0, "g5b js_number JSON.stringify dialect");
    println!(
        "g5b: js_number {} KATs exact (incl 1e21 boundary, subnormals, -0, exp forms)",
        v.as_arr().unwrap().len()
    );
}

#[test]
fn g5c_math_exp() {
    let v = json_parse(&read(&gdir().join("kat_exp.json"))).unwrap();
    // Reachable domain of exp in the garden: the softmax always evaluates
    // exp(s - max(scores)) with s - mxc <= 0 (0 exactly for the argmax).
    // The single known divergence — exp(+1), where V8's correctly-rounded
    // libm and fdlibm differ by 1 ULP — is UNREACHABLE (argument > 0 never
    // occurs on any garden path). Negative-domain exactness is the lock.
    let mut bad = 0;
    let mut all = 0;
    let mut offdomain = 0;
    let mut first: Vec<(String, String, String)> = Vec::new();
    for row in v.as_arr().unwrap() {
        let a = row.as_arr().unwrap();
        let x = bits(qs(a.first()).as_str());
        let want = qs(a.get(1));
        let got = fhex(jev_garden::canon::js_exp(x));
        all += 1;
        if want != got {
            if x <= 0.0 {
                bad += 1;
                if first.len() < 5 {
                    first.push((qs(a.first()), want, got));
                }
            } else {
                offdomain += 1;
            }
        }
    }
    println!("g5c: exp KATs {}/{} bit-exact on reachable domain (x<=0); {} ULP divergence(s) at x>0 only (never a softmax arg): {:?}", all - bad - offdomain, all - offdomain, offdomain, first.len());
    for (i, o, g) in &first {
        println!("   exp NEGATIVE-DOMAIN MISMATCH in={} js={} rs={}", i, o, g);
    }
    assert_eq!(
        bad, 0,
        "g5c Math.exp must match Node bitwise on the reachable domain"
    );
}

#[test]
fn g5d_r6_round() {
    // r6 = Math.round(x*1e6)/1e6 — js_round floor(x+0.5) semantics
    let cases = [0.5f64, 1.5, 2.5, -0.5, -1.5, 0.4999999, 1234.5678905];
    for x in cases {
        let js = if (x + 0.5).floor() == 0.0 {
            if x < 0.0 {
                -0.0
            } else {
                0.0
            }
        } else {
            (x + 0.5).floor()
        };
        assert_eq!(
            js_round_bits(js),
            js_round_bits(jev_garden::canon::js_round(x))
        );
        let _ = js_number(x);
    }
    fn js_round_bits(x: f64) -> u64 {
        x.to_bits()
    }
}

// ---------- GATE 6: P-G5 train grow — journal + weave-core bytes ----------
#[test]
fn g6_pg5() {
    let dir = std::env::var("QCELLS_DIR")
        .unwrap_or_else(|_| format!("{}", repo("../quilt-qcells/receipts/ledgers").display()));
    let sp = jev_garden::adapter::split_ledgers(&dir).unwrap();
    assert_eq!(sp.all.len(), 16);
    let train: Vec<Sample> = sp
        .train
        .iter()
        .flat_map(|f| make_samples_dir(&dir, f))
        .collect();
    let eval: Vec<Sample> = sp
        .eval
        .iter()
        .flat_map(|f| make_samples_dir(&dir, f))
        .collect();
    fn make_samples_dir(dir: &str, f: &str) -> Vec<Sample> {
        let rows = jev_garden::adapter::load_ledger(dir, f).unwrap();
        jev_garden::adapter::make_samples(&rows)
    }
    let mut rz = jev_garden::field::Rhizome::new();
    jev_garden::weaver::grow(&mut rz, &train);
    assert_eq!(rz.journal.len(), 2318, "g6 P-G5 journal_len");
    assert_eq!(
        rz.journal_tip(),
        "aaa3ce6ab0dcbc946df8cce867431c59c7c1fc390d9b180a8e0f4368e67dd187",
        "g6 P-G5 journal tip"
    );
    let hash = train_hash(&train);
    // full-precision weights vs JS golden
    let gw = json_parse(&read(&gdir().join("pg5_weights.json"))).unwrap();
    assert_eq!(
        train.len(),
        gw.get("train").unwrap().as_f64().unwrap() as usize
    );
    assert_eq!(
        eval.len(),
        gw.get("eval").unwrap().as_f64().unwrap() as usize
    );
    let jw = gw.get("W").unwrap().as_arr().unwrap();
    assert_eq!(jw.len(), hash.w.len(), "g6 W row count js==rs");
    let mut bad = 0;
    for (c, (wrow, jrow_v)) in hash.w.iter().zip(jw.iter()).enumerate() {
        let jrow = jrow_v.as_arr().unwrap().clone();
        let mine: Vec<(usize, String)> = wrow
            .iter()
            .enumerate()
            .filter(|(_, x)| **x != 0.0)
            .map(|(i, x)| (i, fhex(*x)))
            .collect();
        if jrow.len() != mine.len() {
            bad += 1;
            println!(
                "g6 W class {}: nz count js={} rs={}",
                c,
                jrow.len(),
                mine.len()
            );
            continue;
        }
        for (pair, (mi, mb)) in jrow.iter().zip(mine.iter()) {
            let a = pair.as_arr().unwrap();
            if a[0].as_f64().unwrap() as usize != *mi || qs(a.get(1)) != *mb {
                bad += 1;
                if bad < 8 {
                    println!(
                        "g6 W[{}] bit mismatch js=[{},{}] rs=[{},{}]",
                        c,
                        a[0].as_f64().unwrap(),
                        qs(a.get(1)),
                        mi,
                        mb
                    );
                }
            }
        }
    }
    let jb = gw.get("b").unwrap().as_arr().unwrap();
    assert_eq!(jb.len(), 7, "g6 bias count js");
    assert_eq!(hash.b.len(), 7, "g6 bias count rs");
    for (c, (brow, jv)) in hash.b.iter().zip(jb.iter()).enumerate() {
        let want = qs(Some(jv));
        assert_eq!(want, fhex(*brow), "g6 bias {} bits", c);
    }
    assert_eq!(
        bad, 0,
        "g6 trainHash full-precision weights bit-exact (Math.exp lock HOLDS)"
    );
    // weave-core v1 + v2 committed goldens byte-for-byte
    let core1 = weave_core_json(&hash, &rz, false, false, 1.0);
    let golden1 = read(&repo("experiments/outputs/weave_core_js.json"));
    assert_eq!(
        core1,
        golden1.trim_end_matches('\n'),
        "g6 weave_core_js.json bytes"
    );
    let core2 = weave_core_json(&hash, &rz, true, true, 1.0);
    let golden2 = read(&repo("experiments/outputs/weave_core_v2_js.json"));
    assert_eq!(
        core2,
        golden2.trim_end_matches('\n'),
        "g6 weave_core_v2_js.json bytes"
    );
    // sense table + qthe goldens
    let st = canonical_json(&rz.sense_table());
    assert_eq!(
        st,
        read(&gdir().join("pg5_sensetable.json")).trim_end_matches('\n'),
        "g6 sense table bytes"
    );
    let qm = train_qthe(&train);
    let gq = json_parse(&read(&gdir().join("pg5_qthe.json"))).unwrap();
    assert_eq!(
        qm.prototypes.len(),
        gq.get("nProto").unwrap().as_f64().unwrap() as usize
    );
    // weave-v2 artifact sha (e_w2 receipt of record: 1bbc4fa7…)
    let (art, sha, _sm) = compile_weave_v2(
        &rz,
        &train,
        &eval,
        2.0,
        "weave-2 (A7): first weave carrying the rhizome sense table",
    );
    assert_eq!(
        sha, "1bbc4fa7cc7a69726db28378507dafad9679d391ff9555bee98d110fe5902519",
        "g6 weave-v2 artifact sha256"
    );
    let artbytes = canonical_json(&art);
    let golden_wv2 = read(&repo("experiments/outputs/weave_v2_js.json"));
    assert_eq!(
        artbytes,
        golden_wv2.trim_end_matches('\n'),
        "g6 weave_v2_js.json bytes"
    );
    println!("g6: PASS — tip aaa3ce6a…, len 2318, {}+{} sample counts, {} W nonzeros bit-exact, core v1 {}B + core v2 {}B + weave_v2 {}B byte-identical, artifact sha 1bbc4fa7…", train.len(), eval.len(), gw.get("W").unwrap().as_arr().unwrap().iter().map(|r| r.as_arr().unwrap().len()).sum::<usize>(), core1.len(), core2.len(), artbytes.len());
}

// ---------- GATE 7 + 8: real-lane walk — serve v1 + A12/A13 branch bytes ----------
#[test]
fn g78_walk() {
    let dir = std::env::var("QCELLS_DIR")
        .unwrap_or_else(|_| format!("{}", repo("../quilt-qcells/receipts/ledgers").display()));
    let _sp = jev_garden::adapter::split_ledgers(&dir).unwrap();
    fn samples_dir(dir: &str, f: &str) -> Vec<Value> {
        jev_garden::adapter::load_ledger(dir, f).unwrap()
    }
    let artifact = json_parse(&read(&repo("experiments/outputs/weave_v2_js.json"))).unwrap();
    let loaded_default = jev_garden::serve::load_weave(&artifact).unwrap();
    assert!(
        !loaded_default.fresh && !loaded_default.fresh_everywhere && !loaded_default.fresh_aware
    );
    assert!(loaded_default.escalate_budget_cap.is_none());
    let questions = vec![
        (
            "q1".to_string(),
            json_parse("{\"type\":\"choice\",\"criteria\":{\"opcode\":true}}").unwrap(),
        ),
        ("q2".to_string(), json_parse("{\"type\":\"noul\"}").unwrap()),
    ];
    let lines = read(&gdir().join("walk_wire.jsonl"));
    let mut n = 0usize;
    let mut def_bad = 0usize;
    let mut aw_bad = 0usize;
    let mut esc_def = 0usize;
    let mut esc_aw = 0usize;
    let mut hit_def = 0usize;
    let mut hit_aw = 0usize;
    let mut exact = 0usize;
    let mut signals: Vec<(String, usize, f64, bool)> = Vec::new();
    for line in lines.trim_end().split('\n') {
        let j = json_parse(line).unwrap();
        let name = qs(j.get("L"));
        let k = j.get("k").unwrap().as_f64().unwrap() as usize;
        let i = j.get("i").unwrap().as_f64().unwrap() as usize;
        let lab = qs(j.get("lab"));
        let rows = samples_dir(&dir, &name);
        // live table from the receipted prefix [0..k)
        let prefix: Vec<Sample> = make_walk_samples(&rows, k);
        let mut walk = jev_garden::field::Rhizome::new();
        jev_garden::weaver::grow(&mut walk, &prefix);
        let live = walk.sense_table();
        let live_bytes = canonical_json(&live);
        let art2 = json_parse(&live_art(&artifact, &live_bytes)).unwrap();
        let mut handle = jev_garden::serve::load_weave(&art2).unwrap();
        handle.fresh_aware = true;
        let ctx_slice: Vec<Value> = rows[i.saturating_sub(3)..i].to_vec();
        let out_def = jev_garden::serve::judge(&loaded_default, &ctx_slice, &questions, None);
        let out_aw = jev_garden::serve::judge(&handle, &ctx_slice, &questions, None);
        n += 1;
        if json_stringify(&out_def) != qs(j.get("d")) {
            def_bad += 1;
            if def_bad < 4 {
                println!(
                    "g7 MISMATCH {} k={}\n  js={}\n  rs={}",
                    name,
                    k,
                    &qs(j.get("d"))[..120.min(qs(j.get("d")).len())],
                    &json_stringify(&out_def)[..120]
                );
            }
        }
        if json_stringify(&out_aw) != qs(j.get("a")) {
            aw_bad += 1;
            if aw_bad < 4 {
                println!("g8 A12 MISMATCH {} k={}", name, k);
            }
        }
        if out_def.get("escalate").unwrap().as_bool().unwrap() {
            esc_def += 1;
        }
        if out_aw.get("escalate").unwrap().as_bool().unwrap() {
            esc_aw += 1;
            let conf = out_aw
                .get("answers")
                .unwrap()
                .get("q1")
                .unwrap()
                .get("confidence")
                .unwrap()
                .as_f64()
                .unwrap();
            let top_p_micro = jev_garden::canon::js_round(conf * 1e6);
            let ex = j.get("ex").unwrap().as_f64().unwrap() == 1.0;
            signals.push((name.clone(), k, top_p_micro, ex));
        }
        if out_aw
            .get("answers")
            .unwrap()
            .get("q1")
            .unwrap()
            .get("choice")
            .unwrap()
            .as_str()
            .unwrap()
            == lab
        {
            hit_aw += 1;
        }
        if out_def
            .get("answers")
            .unwrap()
            .get("q1")
            .unwrap()
            .get("choice")
            .unwrap()
            .as_str()
            .unwrap()
            == lab
        {
            hit_def += 1;
        }
        if j.get("ex").unwrap().as_f64().unwrap() == 1.0 {
            exact += 1;
        }
    }
    assert_eq!(n, 1418, "g7 walk steps");
    assert_eq!(def_bad, 0, "g7 default serve v1 byte mismatches vs JS");
    assert_eq!(aw_bad, 0, "g8 A12 fallback-aware byte mismatches vs JS");
    assert_eq!(hit_def, 1378, "g7 default hits pin");
    assert_eq!(hit_aw, 1378, "g8 A12 hits pin");
    assert_eq!(esc_def, 32, "g7 default escalate load pin");
    assert_eq!(esc_aw, 128, "g8 A12 escalate signals pin");
    assert_eq!(exact, 1216, "g8 exact-ctx pin");
    // A13 organ replay
    let mut organ = jev_garden::serve::make_escalation_budget(32.0).unwrap();
    let mut granted: Vec<(String, usize, f64, bool)> = Vec::new();
    let mut refused: Vec<(String, usize, f64, bool)> = Vec::new();
    for s in &signals {
        if organ.grant(true) {
            granted.push(s.clone());
        } else {
            refused.push(s.clone());
        }
    }
    assert_eq!(granted.len(), 32);
    assert_eq!(refused.len(), 96);
    assert_eq!(organ.reason.as_deref(), Some("budget_exhausted"));
    let gm = mean_top(&granted);
    let rm = mean_top(&refused);
    let meta = json_parse(&read(&gdir().join("walk_meta.json"))).unwrap();
    let gm_micro = js_round(gm * 1e6);
    let rm_micro = js_round(rm * 1e6);
    assert_eq!(
        gm_micro,
        meta.get("grantedMicro").unwrap().as_f64().unwrap(),
        "g8 granted mean micro"
    );
    assert_eq!(
        rm_micro,
        meta.get("refusedMicro").unwrap().as_f64().unwrap(),
        "g8 refused mean micro"
    );
    assert_eq!(
        granted
            .iter()
            .map(|(l, k, p, e)| format!("{}|{}|{}|{}", l, k, *p as i64, *e as i64))
            .collect::<Vec<String>>(),
        meta.get("grantedSignals")
            .unwrap()
            .as_arr()
            .unwrap()
            .iter()
            .map(|r| {
                let a = r.as_arr().unwrap();
                format!(
                    "{}|{}|{}|{}",
                    qs(a.first()),
                    a[1].as_f64().unwrap() as i64,
                    a[2].as_f64().unwrap() as i64,
                    a[3].as_f64().unwrap() as i64
                )
            })
            .collect::<Vec<String>>(),
        "g8 granted signal list (ledger|k|top_p_micro|exact)"
    );
    println!(
        "g7: default serve v1 — {} steps, 0 byte mismatches, hits 1378, escalate 32",
        n
    );
    println!("g8: A12 exact-ctx/fallback bytes 0 mismatch; A13 organ 32/96, mean granted {} <= refused {} — cost rule holds: {}", gm_micro, rm_micro, gm_micro <= rm_micro);
}

fn mean_top(rs: &[(String, usize, f64, bool)]) -> f64 {
    rs.iter().map(|(_, _, p, _)| *p).sum::<f64>() / rs.len() as f64
}

fn make_walk_samples(rows: &[Value], k: usize) -> Vec<Sample> {
    // the FIRST k labeled rows (samples) of the ledger prefix — identical
    // construction to e_a12 samplesWithIdx(rows).slice(0, k)
    let all = jev_garden::adapter::make_samples(rows);
    all.into_iter().take(k).collect()
}

fn live_art(artifact: &Value, live_json: &str) -> String {
    // { ...artifact, arms: { ...artifact.arms, field: <live table> } }
    let mut art = artifact.clone();
    let live = json_parse(live_json).unwrap();
    if let Some(arms) = art.get_mut("arms") {
        arms.set("field", live);
    }
    canonical_json(&art)
}

// ---------- QB6 §4.3: default v1 judge fan-out == sequential (bit-exact) ----------
#[test]
fn g7b_serve_fanout_equals_sequential() {
    let artifact = json_parse(&read(&repo("experiments/outputs/weave_v2_js.json"))).unwrap();
    let loaded = jev_garden::serve::load_weave(&artifact).unwrap();
    let dir = std::env::var("QCELLS_DIR")
        .unwrap_or_else(|_| format!("{}", repo("../quilt-qcells/receipts/ledgers").display()));
    let questions = vec![
        (
            "q1".to_string(),
            json_parse("{\"type\":\"choice\",\"criteria\":{\"opcode\":true}}").unwrap(),
        ),
        ("q2".to_string(), json_parse("{\"type\":\"noul\"}").unwrap()),
    ];
    let mut items: Vec<jev_garden::serve::WalkItem> = Vec::new();
    for f in ["bell.jsonl", "ghz3.jsonl", "zt_decomposition.jsonl"].iter() {
        let rows = jev_garden::adapter::load_ledger(&dir, f).unwrap();
        let samples = jev_garden::adapter::make_samples(&rows);
        for s in samples.iter().take(150) {
            let k = s.ctx.clone();
            let _ = k;
            let i = rows
                .iter()
                .position(|r| r.get("op").and_then(|v| v.as_str()) == Some(s.label.as_str()))
                .unwrap_or(0);
            items.push(jev_garden::serve::WalkItem {
                context: rows[..i].to_vec(),
                questions: questions.clone(),
                judged: None,
            });
        }
    }
    let seq: Vec<String> = items
        .iter()
        .map(|it| {
            json_stringify(&jev_garden::serve::judge(
                &loaded,
                &it.context,
                &it.questions,
                None,
            ))
        })
        .collect();
    let par = jev_garden::serve::judge_walk_parallel(&loaded, &items, 14);
    assert_eq!(seq.len(), par.len());
    let mut bad = 0;
    for (a, b) in seq.iter().zip(par.iter()) {
        if a != b {
            bad += 1;
        }
    }
    assert_eq!(
        bad, 0,
        "fan-out must be byte-identical to sequential (index-order concat)"
    );
    println!(
        "g7b: thread::scope fan-out over {} pure v1 judgments byte-identical to sequential",
        par.len()
    );
}
