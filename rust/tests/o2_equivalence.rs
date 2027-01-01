//! O2 bit-exactness gate (M0/O1 lane style): the restructured journal chain
//! (reused preimage scratch, borrowed prev, no row clone) over the
//! restructured sha256 (LUT hex, in-place finish, slice compress) must
//! produce BYTE-IDENTICAL row hashes to the pre-O2 code. The old sha
//! mechanics are embedded below as reference; the old chain composition
//! (`canonical_json([prev, row])` + `sha256_hex_str`) runs through the
//! retained public API. Fuzz: xorshift64 rows + a 200-row mixed chain.
#![forbid(unsafe_code)]

use jev_garden::canon::{canonical_chain_preimage, canonical_json, sha256_hex, Value};
use jev_garden::field::{context_cell, Rhizome, GENESIS};

/// The PRE-O2 canon.rs Sha256, verbatim (fixed-buffer update with per-block
/// chunk copy, Vec-tail finish, format!-hex).
mod old_sha {
    #[derive(Clone)]
    pub struct Sha256 {
        h: [u32; 8],
        buf: [u8; 64],
        buflen: usize,
        total: u64,
    }
    impl Sha256 {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        pub fn new() -> Sha256 {
            Sha256 {
                h: [
                    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                    0x1f83d9ab, 0x5be0cd19,
                ],
                buf: [0u8; 64],
                buflen: 0,
                total: 0,
            }
        }
        pub fn update(mut self, data: &[u8]) -> Self {
            self.total = self.total.wrapping_add(data.len() as u64);
            let mut i = 0usize;
            if self.buflen > 0 {
                let take = std::cmp::min(64 - self.buflen, data.len());
                self.buf[self.buflen..self.buflen + take].copy_from_slice(&data[..take]);
                self.buflen += take;
                i = take;
                if self.buflen == 64 {
                    let chunk = self.buf;
                    self.compress(&chunk);
                    self.buflen = 0;
                }
            }
            while data.len() - i >= 64 {
                let mut chunk = [0u8; 64];
                chunk.copy_from_slice(&data[i..i + 64]);
                self.compress(&chunk);
                i += 64;
            }
            if i < data.len() {
                let rest = data.len() - i;
                self.buf[..rest].copy_from_slice(&data[i..]);
                self.buflen = rest;
            }
            self
        }
        fn compress(&mut self, chunk: &[u8; 64]) {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([
                    chunk[4 * i],
                    chunk[4 * i + 1],
                    chunk[4 * i + 2],
                    chunk[4 * i + 3],
                ]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (
                self.h[0], self.h[1], self.h[2], self.h[3], self.h[4], self.h[5], self.h[6],
                self.h[7],
            );
            #[allow(clippy::needless_range_loop)]
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ ((!e) & g);
                let t1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(Self::K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            self.h[0] = self.h[0].wrapping_add(a);
            self.h[1] = self.h[1].wrapping_add(b);
            self.h[2] = self.h[2].wrapping_add(c);
            self.h[3] = self.h[3].wrapping_add(d);
            self.h[4] = self.h[4].wrapping_add(e);
            self.h[5] = self.h[5].wrapping_add(f);
            self.h[6] = self.h[6].wrapping_add(g);
            self.h[7] = self.h[7].wrapping_add(hh);
        }
        pub fn finish(mut self) -> [u8; 32] {
            let bitlen = self.total.wrapping_mul(8);
            let mut tail = Vec::with_capacity(128);
            tail.extend_from_slice(&self.buf[..self.buflen]);
            tail.push(0x80);
            while tail.len() % 64 != 56 {
                tail.push(0);
            }
            tail.extend_from_slice(&bitlen.to_be_bytes());
            for chunk in tail.chunks_exact(64) {
                let mut c64 = [0u8; 64];
                c64.copy_from_slice(chunk);
                self.compress(&c64);
            }
            let mut out = [0u8; 32];
            for (i, v) in self.h.iter().enumerate() {
                out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
            }
            out
        }
    }
    pub fn sha256_hex(data: &[u8]) -> String {
        let d = Sha256::new().update(data).finish();
        let mut s = String::with_capacity(64);
        for b in d {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }
}

/// Deterministic xorshift64 fuzz stream (test-local).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn fuzz_value(rng: &mut Rng, depth: u32) -> Value {
    let pick = rng.f();
    if depth == 0 || pick < 0.25 {
        let p = rng.f();
        if p < 0.25 {
            Value::Num((rng.f() * 1e6 - 5e5) / 1e6)
        } else if p < 0.45 {
            Value::Num((rng.f() * 1e9).floor())
        } else if p < 0.55 {
            Value::Bool(rng.f() < 0.5)
        } else if p < 0.62 {
            Value::Null
        } else {
            let pool = [
                "receipt",
                "ctx/44|7",
                "quote\"d",
                "back\\slash",
                "tab\tctl\u{1}",
                "é ünicode",
                "",
                "0",
                "row_hash",
            ];
            Value::Str(pool[(rng.f() * pool.len() as f64) as usize].to_string())
        }
    } else if pick < 0.55 {
        let n = (rng.f() * 4.0) as usize;
        Value::Arr((0..n).map(|_| fuzz_value(rng, depth - 1)).collect())
    } else {
        let n = (rng.f() * 5.0) as usize;
        let keys = ["seq", "kind", "context", "cell", "gamma", "op", "tag", "zz"];
        let mut pairs = Vec::new();
        for _ in 0..n {
            let k = keys[(rng.f() * keys.len() as f64) as usize];
            pairs.push((k.to_string(), fuzz_value(rng, depth - 1)));
        }
        Value::Obj(pairs)
    }
}

#[test]
fn o2_sha_mechanics_equivalence() {
    let mut rng = Rng(0x02E0E1E2E3);
    let lens: Vec<usize> = (0..300usize)
        .chain([511, 512, 513, 1000, 1023, 1024, 4095, 4096, 65535, 65536])
        .collect();
    for &len in &lens {
        let data: Vec<u8> = (0..len).map(|_| (rng.next() & 0xff) as u8).collect();
        let new_hex = sha256_hex(&data);
        let old_hex = old_sha::sha256_hex(&data);
        assert_eq!(new_hex, old_hex, "sha hex mismatch at len {len}");
        let splits: Vec<usize> = if len <= 130 {
            (0..=len).collect()
        } else {
            vec![0, 1, 55, 56, 63, 64, 65, 127, 128, len / 2, len - 1, len]
        };
        for sp in splits {
            let a = jev_garden::canon::Sha256::new()
                .update(&data[..sp])
                .update(&data[sp..])
                .finish_hex();
            let b = {
                // the pre-O2 format!-hex, byte by byte (1.75 clippy: no
                // format-collect from an iterator)
                let d = old_sha::Sha256::new()
                    .update(&data[..sp])
                    .update(&data[sp..])
                    .finish();
                let mut s = String::with_capacity(64);
                for byte in d {
                    s.push_str(&format!("{byte:02x}"));
                }
                s
            };
            assert_eq!(a, b, "split {sp} at len {len}");
            assert_eq!(a, new_hex);
        }
    }
}

#[test]
fn o2_chain_preimage_equivalence() {
    let mut rng = Rng(0x02F0F1F2F3);
    let tip64 = "aaa3ce6a0123456789abcdef0123456789abcdef0123456789abcdef01234567";
    for i in 0..1024usize {
        let row = fuzz_value(&mut rng, 3);
        let prev = if i % 2 == 0 { GENESIS } else { tip64 };
        // skip = None: writer == canonical_json([prev, row])
        let mut buf = String::new();
        canonical_chain_preimage(prev, &row, None, &mut buf);
        let old = canonical_json(&Value::Arr(vec![Value::Str(prev.to_string()), row.clone()]));
        assert_eq!(buf, old, "preimage mismatch at {i}");
        assert_eq!(
            sha256_hex(buf.as_bytes()),
            old_sha::sha256_hex(old.as_bytes()),
            "preimage hash mismatch at {i}"
        );
        // skip = Some("row_hash"): writer == del-then-canonical_json
        let mut with_hash = match row {
            Value::Obj(mut p) => {
                p.push(("row_hash".to_string(), Value::Str(tip64.to_string())));
                Value::Obj(p)
            }
            other => Value::Obj(vec![
                ("v".to_string(), other),
                ("row_hash".to_string(), Value::Str(tip64.to_string())),
            ]),
        };
        let mut buf2 = String::new();
        canonical_chain_preimage(prev, &with_hash, Some("row_hash"), &mut buf2);
        with_hash.del("row_hash");
        let old2 = canonical_json(&Value::Arr(vec![Value::Str(prev.to_string()), with_hash]));
        assert_eq!(buf2, old2, "skip-preimage mismatch at {i}");
        assert_eq!(
            sha256_hex(buf2.as_bytes()),
            old_sha::sha256_hex(old2.as_bytes()),
            "skip-preimage hash mismatch at {i}"
        );
    }
}

#[test]
fn o2_journal_chain_byte_identical_to_old_chain() {
    let mut rng = Rng(0x03A0B0C0);
    let mut rz = Rhizome::new();
    let mut prev = GENESIS.to_string();
    let mut expected: Vec<String> = Vec::new();
    let ops = ["LINK", "BIND", "TICK", "EFFECT", "VIEW", "FORGET", "PROOF"];
    let old_chain_push = |prev: &mut String, expected: &mut Vec<String>, row: &Value| {
        let pre = canonical_json(&Value::Arr(vec![Value::Str(prev.clone()), row.clone()]));
        let tip = old_sha::sha256_hex(pre.as_bytes());
        expected.push(tip.clone());
        *prev = tip;
    };
    let mut seq_n = 0u64; // Rhizome.seq only increments in deform/observe, NOT in bare append
    for i in 0..200usize {
        let pick = rng.f();
        if pick < 0.4 {
            seq_n += 1;
            let seq = seq_n as f64;
            let ctx = format!("ctx/{}", i % 13);
            let gamma = (i % 17) as f64 / 16.0;
            rz.deform(&ctx, gamma, 0.0, "bench");
            let row = Value::Obj(vec![
                ("seq".to_string(), Value::Num(seq)),
                ("kind".to_string(), Value::Str("deform".to_string())),
                ("context".to_string(), Value::Str(ctx.clone())),
                (
                    "cell".to_string(),
                    Value::Str(context_cell(&ctx, &rz.lattice)),
                ),
                ("gamma".to_string(), Value::Num(gamma)),
                ("eta".to_string(), Value::Num(1.0 - gamma)),
                ("delta".to_string(), Value::Num(0.5)),
                ("tag".to_string(), Value::Str("bench".to_string())),
            ]);
            old_chain_push(&mut prev, &mut expected, &row);
        } else if pick < 0.7 {
            seq_n += 1;
            let seq = seq_n as f64;
            let ctx = format!("c{}", i % 7);
            let op = ops[i % ops.len()];
            rz.observe(&ctx, op, "receipt");
            let row = Value::Obj(vec![
                ("seq".to_string(), Value::Num(seq)),
                ("kind".to_string(), Value::Str("observe".to_string())),
                ("context".to_string(), Value::Str(ctx.clone())),
                (
                    "cell".to_string(),
                    Value::Str(context_cell(&ctx, &rz.lattice)),
                ),
                ("op".to_string(), Value::Str(op.to_string())),
                ("source".to_string(), Value::Str("receipt".to_string())),
            ]);
            old_chain_push(&mut prev, &mut expected, &row);
        } else {
            // Value::set is a no-op on non-Obj rows (old AND new code alike),
            // so a non-Obj append stores no row_hash — constrain the
            // chain-append fuzz to Obj rows to keep the chain well-defined.
            let row = match fuzz_value(&mut rng, 2) {
                Value::Obj(pairs) => Value::Obj(pairs),
                other => Value::Obj(vec![("v".to_string(), other)]),
            };
            rz.append(row.clone());
            old_chain_push(&mut prev, &mut expected, &row);
        }
    }
    assert_eq!(rz.journal.len(), expected.len());
    for (i, row) in rz.journal.iter().enumerate() {
        let got = row.get("row_hash").and_then(|v| v.as_str()).unwrap_or("");
        assert_eq!(got, expected[i], "journal row {i} hash");
    }
    let (ok, at) = rz.verify_journal();
    assert!(
        ok && at == expected.len() as u64,
        "verify_journal {ok} {at}"
    );
    assert_eq!(rz.journal_tip(), prev);
}
