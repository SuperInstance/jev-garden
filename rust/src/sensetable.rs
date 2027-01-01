// sensetable.rs — serve-time rebuild of the rhizome prior from the weave
// artifact's serialized sense table (src/sensetable.mjs). The neighborhood
// law is EXACTLY field.prior(): radius-2, w = (γ+1e-9)/(1+d) with γ from the
// r6-quantized table; A9 priorCounted mirrors field.prior_counted_from over
// the serialized aggregate. Iteration = serialized array order (sorted at
// compile time) — identity is in the table bytes.

use crate::canon::{build_lattice, hex_dist, OrdMap, Value};
use crate::field::{context_cell, op_index, parse_qr, OPS};

#[derive(Clone)]
pub struct SenseTablePrior {
    pub lattice: Vec<String>,
    pub cells: std::collections::HashMap<String, (f64, f64)>, // key -> (G, aSum)
    pub observed: OrdMap<Vec<(String, f64)>>,
    cell_of_ctx: OrdMap<String>,
}

impl SenseTablePrior {
    pub fn from_value(table: &Value) -> SenseTablePrior {
        let lattice = build_lattice(4);
        let mut cells = std::collections::HashMap::new();
        if let Some(Value::Obj(entries)) = table.get("cells") {
            for (k, v) in entries {
                let g = v.get("G").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let asum = v.get("aSum").and_then(|x| x.as_f64()).unwrap_or(0.0);
                cells.insert(k.clone(), (g, asum));
            }
        }
        let mut observed: OrdMap<Vec<(String, f64)>> = OrdMap::new();
        if let Some(Value::Arr(rows)) = table.get("observed") {
            for row in rows {
                if let Value::Arr(pair) = row {
                    if pair.len() == 2 {
                        if let (Value::Str(ctx), Value::Obj(ops)) = (&pair[0], &pair[1]) {
                            observed.entry(ctx, Vec::new).extend(
                                ops.iter()
                                    .map(|(k, v)| (k.clone(), v.as_f64().unwrap_or(0.0))),
                            );
                        }
                    }
                }
            }
        }
        let mut cell_of_ctx: OrdMap<String> = OrdMap::new();
        for ctx in observed.keys_ordered() {
            let k = context_cell(ctx, &lattice);
            cell_of_ctx.entry(ctx, || k);
        }
        SenseTablePrior {
            lattice,
            cells,
            observed,
            cell_of_ctx,
        }
    }

    pub fn has(&self, ctx: &str) -> bool {
        self.observed.has(ctx)
    }

    pub fn n_observed(&self) -> usize {
        self.observed.len()
    }

    /// radius-2 lattice prior from the serialized table (field.mjs law).
    pub fn prior(&self, context: &str, radius: f64) -> [f64; 7] {
        let cell_key = context_cell(context, &self.lattice);
        let (cq, cr) = parse_qr(&cell_key);
        let mut votes = [0.0f64; 7];
        let mut total = 0.0f64;
        for (ctx, m) in self.observed.iter() {
            let c2 = self.cell_of_ctx.get(ctx).cloned().unwrap_or_default();
            let (q, r) = parse_qr(&c2);
            let d = hex_dist(cq, cr, q, r);
            if d > radius {
                continue;
            }
            let (cg, casum) = self.cells.get(&c2).copied().unwrap_or((0.0, 0.0));
            let gamma = if casum > 0.0 { cg / casum } else { 0.0 };
            let w = (gamma + 1e-9) / (1.0 + d);
            for (op, c) in m.iter() {
                let wc = w * *c;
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

    /// A9 fresh-memory prior (exact Rhizome.priorCounted law over the
    // serialized aggregate). Integer counts — exact cross-substrate.
    pub fn prior_counted(&self, context: &str) -> [f64; 7] {
        let mut global = [0.0f64; 7];
        let mut total_obs = 0.0f64;
        for (_ctx, m) in self.observed.iter() {
            for (op, c) in m.iter() {
                if let Some(gi) = op_index(op) {
                    global[gi] += c;
                }
                total_obs += c;
            }
        }
        let mut probs = [0.0f64; 7];
        if let Some(m) = self.observed.get(context) {
            let mut tot = 0.0f64;
            for o in OPS.iter() {
                tot += m
                    .iter()
                    .find(|(k, _)| k == o)
                    .map(|(_, c)| *c)
                    .unwrap_or(0.0);
            }
            for (i, o) in OPS.iter().enumerate() {
                let cnt = m
                    .iter()
                    .find(|(k, _)| k == o)
                    .map(|(_, c)| *c)
                    .unwrap_or(0.0);
                probs[i] = (cnt + 1.0) / (tot + OPS.len() as f64);
            }
        } else {
            for i in 0..OPS.len() {
                probs[i] = if total_obs > 0.0 {
                    (global[i] + 1.0) / (total_obs + OPS.len() as f64)
                } else {
                    1.0 / OPS.len() as f64
                };
            }
        }
        probs
    }
}
