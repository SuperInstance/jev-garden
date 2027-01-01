//! O2 class A bit-exactness gate (M0/O1 lane style): the restructured sha256
//! mechanics in canon.rs (LUT hex, in-place finish, slice compress) must be
//! byte-identical to the PRE-O2 mechanics. The old implementation is embedded
//! verbatim as reference; compared over edge lengths + 65KiB classes +
//! xorshift fuzz + incremental splits.
#![forbid(unsafe_code)]

use jev_garden::canon::{sha256, sha256_hex, Sha256};

/// The PRE-O2 canon.rs Sha256, verbatim (per-block chunk copy, Vec-tail
/// finish, format!-hex).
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
}

#[test]
fn o2_sha_mechanics_equivalence() {
    // KAT spine first (family law): empty / abc / 1e6x'a'
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let long = vec![0x61u8; 1_000_000];
    assert_eq!(
        sha256_hex(&long),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
    let mut rng = Rng(0x02E0E1E2E3);
    let lens: Vec<usize> = (0..300usize)
        .chain([511, 512, 513, 1000, 1023, 1024, 4095, 4096, 65535, 65536])
        .collect();
    for &len in &lens {
        let data: Vec<u8> = (0..len).map(|_| (rng.next() & 0xff) as u8).collect();
        let new_hex = sha256_hex(&data);
        let old_hex = old_sha::sha256_hex(&data);
        assert_eq!(new_hex, old_hex, "sha hex mismatch at len {len}");
        assert_eq!(
            sha256(&data),
            old_sha::Sha256::new().update(&data).finish(),
            "digest mismatch at len {len}"
        );
        let splits: Vec<usize> = if len <= 130 {
            (0..=len).collect()
        } else {
            vec![0, 1, 55, 56, 63, 64, 65, 127, 128, len / 2, len - 1, len]
        };
        for sp in splits {
            let a = Sha256::new()
                .update(&data[..sp])
                .update(&data[sp..])
                .finish_hex();
            let b = {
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
