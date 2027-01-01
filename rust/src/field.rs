// field.rs — the Rhizome: garden-dialect hex field (JEVG-GENESIS, ledger
// accumulate ONLY, cell {G,E,D,aSum,n,touched,strength,prob}). Port of
// src/field.mjs; the chain hashes the row BEFORE row_hash exists (verify
// strips it) — a different preimage shape from exoj. Iteration orders here
// are identity (prior() float sums ride on Map insertion order).

use crate::canon::{
    build_lattice, canonical_chain_preimage, cmp_utf16, fnv1a64, hex_dist, json_stringify, r6,
    sha256_hex, OrdMap, Value, HEX_RADIUS_DEFAULT,
};
use std::cmp::Ordering;

pub const GENESIS: &str = "JEVG-GENESIS";
pub const OPS: [&str; 7] = ["LINK", "BIND", "TICK", "EFFECT", "VIEW", "FORGET", "PROOF"];

pub fn op_index(op: &str) -> Option<usize> {
    OPS.iter().position(|o| *o == op)
}

pub fn parse_qr(key: &str) -> (i32, i32) {
    let mut it = key.split(',');
    let q = it.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
    let r = it.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
    (q, r)
}

/// contextCell: lattice[fnv1a64(ctx) % 61] — UTF-16 low-byte FNV (QB6 §1.3).
pub fn context_cell(context: &str, lattice: &[String]) -> String {
    lattice[(fnv1a64(context) % 61) as usize].clone()
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub g: f64,
    pub e: f64,
    pub d: f64,
    pub asum: f64,
    pub n: u64,
    pub touched: u64,
    pub strength: f64,
    pub prob: f64,
}

#[derive(Clone, Debug)]
pub struct Sense {
    pub gamma: f64,
    pub eta: f64,
    pub delta: f64,
    pub active: u64,
    pub zone: f64,
    pub prob_open: f64,
}

pub struct Rhizome {
    pub lattice: Vec<String>,
    pub cells: Vec<Cell>,
    pub cell_idx: std::collections::HashMap<String, usize>,
    pub seq: u64,
    pub journal: Vec<Value>, // Value::Obj rows (incl. row_hash once appended)
    /// context -> op -> count (supervision aggregate; OrdMap = JS Map order)
    pub observed: OrdMap<OrdMap<u64>>,
    /// cached ctx -> cellKey (pure function of ctx; order-free)
    pub ctx_cell: OrdMap<String>,
    pub deformations: u64,
    pub observations: u64,
    /// O2: chain-preimage scratch reused across append/verify_journal. What
    /// is hashed, and in which order, never changes — only the buffer is
    /// reused instead of re-allocated per row.
    preimage: std::cell::RefCell<String>,
}

impl Rhizome {
    pub fn new() -> Rhizome {
        Self::with_radius(HEX_RADIUS_DEFAULT)
    }
    pub fn with_radius(radius: i32) -> Rhizome {
        let lattice = build_lattice(radius);
        let mut cell_idx = std::collections::HashMap::new();
        let mut cells = Vec::new();
        for (i, k) in lattice.iter().enumerate() {
            cell_idx.insert(k.clone(), i);
            cells.push(Cell {
                g: 0.0,
                e: 0.0,
                d: 0.0,
                asum: 0.0,
                n: 0,
                touched: 0,
                strength: 0.0,
                prob: 1.0,
            });
        }
        Rhizome {
            lattice,
            cells,
            cell_idx,
            seq: 0,
            journal: Vec::new(),
            observed: OrdMap::new(),
            ctx_cell: OrdMap::new(),
            deformations: 0,
            observations: 0,
            preimage: std::cell::RefCell::new(String::new()),
        }
    }

    fn cell_key_of(&mut self, ctx: &str) -> String {
        if let Some(k) = self.ctx_cell.get(ctx) {
            return k.clone();
        }
        let k = context_cell(ctx, &self.lattice);
        self.ctx_cell.entry(ctx, || k.clone()).clone()
    }

    /// JEV soft deformation (src/field.mjs deform). alpha = 0.4 sealed.
    pub fn deform(&mut self, context: &str, gamma: f64, surprise: f64, tag: &str) {
        let cell_key = self.cell_key_of(context);
        let i = self.cell_idx[&cell_key];
        let alpha = 0.4;
        let eta = 1.0 - gamma;
        let delta = if surprise > 0.0 {
            0.4 + 0.2 * (1.0 - f64::min(surprise, 1.0))
        } else {
            0.5
        };
        {
            let cell = &mut self.cells[i];
            cell.g += alpha * gamma;
            cell.e += alpha * eta;
            cell.d += alpha * delta;
            cell.asum += alpha;
            cell.touched += 1;
            cell.n += 1;
            if cell.strength < gamma {
                cell.strength = gamma;
            } // Math.max(cell.strength, gamma)
            cell.prob = f64::min(1.0, cell.prob * 0.98 + 0.02);
        }
        self.seq += 1;
        self.deformations += 1;
        let row = Value::Obj(vec![
            ("seq".into(), Value::Num(self.seq as f64)),
            ("kind".into(), Value::Str("deform".into())),
            ("context".into(), Value::Str(context.into())),
            ("cell".into(), Value::Str(cell_key)),
            ("gamma".into(), Value::Num(gamma)),
            ("eta".into(), Value::Num(eta)),
            ("delta".into(), Value::Num(delta)),
            ("tag".into(), Value::Str(tag.into())),
        ]);
        self.append(row);
    }

    /// The only collapse: supervision counter (ctx, op) += 1. Does NOT touch
    //  Δ/prob — garden divergence from exoj (QB6 §1.3).
    pub fn observe(&mut self, context: &str, op: &str, source: &str) {
        let cell_key = self.cell_key_of(context);
        self.seq += 1;
        self.observations += 1;
        let row = Value::Obj(vec![
            ("seq".into(), Value::Num(self.seq as f64)),
            ("kind".into(), Value::Str("observe".into())),
            ("context".into(), Value::Str(context.into())),
            ("cell".into(), Value::Str(cell_key)),
            ("op".into(), Value::Str(op.into())),
            ("source".into(), Value::Str(source.into())),
        ]);
        self.append(row);
        let m = self.observed.entry(context, OrdMap::new);
        *m.entry(op, || 0u64) += 1;
    }

    /// append(row): prev = last row_hash or GENESIS; hash the row BEFORE
    /// row_hash exists (preimage [prev, row]); JS strips row_hash defensively
    /// — new rows never carry it, verify strips it.
    pub fn append(&mut self, mut row: Value) {
        row.del("row_hash"); // the JS destructure strip (no-op on fresh rows)
                             // O2: preimage bytes written into the reused scratch — no row clone,
                             // no intermediate canonical_json String, prev borrowed. Still exactly
                             // ["<prev>", <row-canon>] (equivalence: tests/o2_equivalence.rs).
        let h = {
            let prev: &str = self
                .journal
                .last()
                .and_then(|r| r.get("row_hash"))
                .and_then(|v| v.as_str())
                .unwrap_or(GENESIS);
            let mut pre = self.preimage.borrow_mut();
            pre.clear();
            canonical_chain_preimage(prev, &row, Some("row_hash"), &mut pre);
            sha256_hex(pre.as_bytes())
        };
        row.set("row_hash", Value::Str(h));
        self.journal.push(row);
    }

    pub fn journal_tip(&self) -> String {
        match self.journal.last() {
            Some(r) => r
                .get("row_hash")
                .and_then(|v| v.as_str())
                .unwrap_or(GENESIS)
                .to_string(),
            None => GENESIS.to_string(),
        }
    }

    /// {ok, at}: at = failing row's seq (or journal length when clean).
    pub fn verify_journal(&self) -> (bool, u64) {
        let mut prev: &str = GENESIS;
        for row in &self.journal {
            let stored = row.get("row_hash").and_then(|v| v.as_str()).unwrap_or("");
            // O2: reused scratch + borrowed prev + no row clone; the strip of
            // row_hash moved into the writer (skip), same bytes as del-then-canon
            let h = {
                let mut pre = self.preimage.borrow_mut();
                pre.clear();
                canonical_chain_preimage(prev, row, Some("row_hash"), &mut pre);
                sha256_hex(pre.as_bytes())
            };
            if h != stored {
                let at = row.get("seq").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64;
                return (false, at);
            }
            prev = stored;
        }
        (true, self.journal.len() as u64)
    }

    /// Sense-time rhizome prior (field arm). Radius 2; w = (γ+1e-9)/(1+d);
    /// iteration over the supervision aggregate is Map-insertion order — the
    /// float add order is identity, mirrored here by OrdMap.
    pub fn prior(&self, context: &str, radius: f64) -> [f64; 7] {
        let cell_key = context_cell(context, &self.lattice);
        let (cq, cr) = parse_qr(&cell_key);
        let mut votes = [0.0f64; 7];
        let mut total = 0.0f64;
        for (ctx, m) in self.observed.iter() {
            let c2 = context_cell(ctx, &self.lattice);
            let (q, r) = parse_qr(&c2);
            let d = hex_dist(cq, cr, q, r);
            if d > radius {
                continue;
            }
            let i = self.cell_idx[&c2];
            let cell = &self.cells[i];
            let gamma = if cell.asum > 0.0 {
                cell.g / cell.asum
            } else {
                0.0
            };
            let w = (gamma + 1e-9) / (1.0 + d);
            for (op, c) in m.iter() {
                let wc = w * (*c as f64);
                if let Some(vi) = op_index(op) {
                    votes[vi] += wc;
                }
                total += wc;
            }
        }
        if total <= 0.0 {
            let u = 1.0 / OPS.len() as f64;
            return [u; 7];
        }
        let mut out = [0.0f64; 7];
        for (i, v) in out.iter_mut().enumerate() {
            *v = votes[i] / total;
        }
        out
    }

    /// Addendum A1 (P-G2b): count-based memory prior (exact-context law).
    pub fn prior_counted(&self, context: &str) -> [f64; 7] {
        Self::prior_counted_from(&self.observed, context)
    }

    pub(crate) fn prior_counted_from(observed: &OrdMap<OrdMap<u64>>, context: &str) -> [f64; 7] {
        let mut global = [0u64; 7];
        let mut total_obs = 0u64;
        for (_ctx, m) in observed.iter() {
            for (op, c) in m.iter() {
                if let Some(gi) = op_index(op) {
                    global[gi] += c;
                }
                total_obs += c;
            }
        }
        let mut probs = [0.0f64; 7];
        if let Some(m) = observed.get(context) {
            let mut tot = 0u64;
            for o in OPS.iter() {
                tot += m.get(o).copied().unwrap_or(0);
            }
            for (i, o) in OPS.iter().enumerate() {
                probs[i] = ((m.get(o).copied().unwrap_or(0) as f64) + 1.0)
                    / (tot as f64 + OPS.len() as f64);
            }
        } else {
            for (i, _o) in OPS.iter().enumerate() {
                probs[i] = if total_obs > 0 {
                    (global[i] as f64 + 1.0) / (total_obs as f64 + OPS.len() as f64)
                } else {
                    1.0 / OPS.len() as f64
                };
            }
        }
        probs
    }

    /// Sense-time aggregates (pure). Iteration = lattice order (Map order).
    pub fn sense(&self) -> Sense {
        let (mut g, mut e, mut d) = (0.0, 0.0, 0.0);
        let (mut active, mut zone) = (0u64, 0u64);
        let mut open = 0.0;
        for c in self.cells.iter() {
            if c.touched == 0 {
                continue;
            }
            active += 1;
            let gamma = c.g / c.asum;
            let eta = c.e / c.asum;
            let delta = c.d / c.asum;
            g += gamma;
            e += eta;
            d += delta;
            if (0.4..=0.6).contains(&delta) {
                zone += 1;
            }
            open += c.prob;
        }
        let n = if active == 0 { 1.0 } else { active as f64 };
        Sense {
            gamma: g / n,
            eta: e / n,
            delta: d / n,
            active,
            zone: zone as f64 / n,
            prob_open: open / n,
        }
    }

    /// weave-2 (A7): byte-deterministic sense table (field.mjs senseTable).
    pub fn sense_table(&self) -> Value {
        let mut cell_keys: Vec<String> = Vec::new();
        for ctx in self.observed.keys_ordered() {
            let ck = context_cell(ctx, &self.lattice);
            if !cell_keys.contains(&ck) {
                cell_keys.push(ck);
            }
        }
        cell_keys.sort_by(|a, b| cmp_utf16(a, b));
        let cells = Value::Obj(
            cell_keys
                .iter()
                .map(|k| {
                    let c = &self.cells[self.cell_idx[k]];
                    (
                        k.clone(),
                        Value::Obj(vec![
                            ("G".into(), Value::Num(r6(c.g))),
                            ("aSum".into(), Value::Num(r6(c.asum))),
                        ]),
                    )
                })
                .collect(),
        );
        let mut ctxs: Vec<&String> = self.observed.keys_ordered().iter().collect();
        ctxs.sort_by(|a, b| cmp_utf16(a, b));
        let observed = Value::Arr(
            ctxs.iter()
                .map(|ctx| {
                    let m = self.observed.get(ctx).unwrap();
                    let mut ops: Vec<&String> = m.keys_ordered().iter().collect();
                    ops.sort_by(|a, b| cmp_utf16(a, b));
                    // JS sorts with (x,y)=> x<y ? -1 : 1 — an unspecified op
                    // beyond the comparator keeps V8's order; OPS names only
                    // occur here, and they are distinct: total order.
                    let ops_map = Value::Obj(
                        ops.iter()
                            .map(|o| (o.to_string(), Value::Num(*m.get(o).unwrap() as f64)))
                            .collect(),
                    );
                    Value::Arr(vec![Value::Str((*ctx).clone()), ops_map])
                })
                .collect(),
        );
        Value::Obj(vec![("cells".into(), cells), ("observed".into(), observed)])
    }
}

impl Default for Rhizome {
    fn default() -> Self {
        Self::new()
    }
}

/// Row → token string helper shared with features (tokenOf reads the row).
pub fn row_json(row: &Value) -> String {
    json_stringify(row)
}

/// Ordering helper for the (x < y ? -1 : 1) comparators in field.mjs.
pub fn utf16_cmp(a: &str, b: &str) -> Ordering {
    cmp_utf16(a, b)
}
