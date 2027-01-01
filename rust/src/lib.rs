//! # jev-garden (Rust rebuild, Lane B of the QB6 design)
//!
//! Bit-exact Rust port of the jev-garden JS core: the vendored canon dialect
//! (recursive canonicalJSON, FNV-1a 32/64 over UTF-16 LOW BYTES, the LCG
//! fallback stream, r6), the Rhizome (61-cell hex lattice, ledger-accumulate
//! policy, JEVG-GENESIS chain), the three substrates (qthe / hash / field),
//! the weave compiler (v1 + v2), and the systemone serve path with the
//! registered A7-A13 opt-in branches. JS remains the oracle of record:
//! `cargo test --test differential` gates every byte against goldens captured
//! from Node on Thor (see `rust/js/capture_oracles.mjs`).
//!
//! `canon` is vendored here (not `exoj-core`) per QB6 §5.2 dependency plan:
//! Lane A's published `exoj-core = "0.1"` did not exist at build time. The
//! module is self-contained so root can swap it for the published crate at
//! publish staging without touching any other file.
#![forbid(unsafe_code)]

pub mod adapter;
pub mod canon;
pub mod features;
pub mod field;
pub mod heads;
pub mod sensetable;
pub mod serve;
pub mod weaver;
