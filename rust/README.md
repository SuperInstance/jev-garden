# jev-garden (Rust)

Rust rebuild of the jev-garden judgment garden — rhizome field (JEVG-GENESIS,
ledger-accumulate), QTHE/hash/field heads, weave v1/v2 compiler, systemone
serve with the registered A7–A13 opt-in branches. Zero dependencies,
`#![forbid(unsafe_code)]`, MSRV 1.75.

**JS is the oracle of record.** This crate earns identity through the 8
QB6 §5.2 differential gates, all pinned to goldens captured from Node on
Thor (`js/capture_oracles.mjs`, `tests/goldens/`):

```sh
cargo test --test differential        # 8 gates + fan-out identity
cargo build --release && ./target/release/garden-rs selftest ..   # exit 2 on seal mismatch
```

Perf (Thor, release, load-avg ~5, `thor_math_queue.py` resident — CONTENDED):
trainHash P-G5 **47.6×**, serve walk fan-out **7.7×**, hashFeatures **4.1×**.
SHA-bound ops (journal append) are **0.65–0.7×** vs node:crypto's ARM SHA asm
and fail the perf gate: append-heavy workloads keep the JS path (no unsafe,
no io_uring, per design §4/§6.3).
