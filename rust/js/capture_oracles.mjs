// rust/js/capture_oracles.mjs — regenerates the Rust differential goldens from the
// JS oracle (Node 22/24 on Thor) at the pinned commit. Run from the repo root:
//   node rust/js/capture_oracles.mjs
// Writes rust/tests/goldens/*. Full-precision floats ride as IEEE-754 hex bits.
import { readFileSync, writeFileSync, mkdirSync, statSync } from 'node:fs';
import { canonicalJSON, sha256Hex, fnv1a64, LCG } from '../../src/canon.mjs';
import { Rhizome, buildLattice, contextCell, OPS } from '../../src/field.mjs';
import { qthePack, qtheFeatures, hashFeatures, contextTokens, contextStr, HB, K } from '../../src/features.mjs';
import { trainHash, judgeHash, judgeQthe, ensemble, argmax, top1 } from '../../src/heads.mjs';
import { grow, compileWeave, trainBigramFromSamples } from '../../src/weaver.mjs';
import { loadWeave, judge as serveJudge, makeEscalationBudget, ESCALATE_BELOW } from '../../src/serve.mjs';
import { splitLedgers, loadLedger, makeSamples, injectAnomalies } from '../../adapters/qcells.mjs';
import { SenseTablePrior } from '../../src/sensetable.mjs';

const OUT = new URL('../tests/goldens/', import.meta.url).pathname;
const WV2 = new URL('../../experiments/outputs/weave_v2_js.json', import.meta.url).pathname;
mkdirSync(OUT, { recursive: true });
const fhex = (x) => { const b = new ArrayBuffer(8); new DataView(b).setFloat64(0, x); return [...new Uint8Array(b)].map((v) => v.toString(16).padStart(2, '0')).join(''); };
const wr = (name, txt) => { writeFileSync(OUT + name, txt); console.log('wrote', name, txt.length); };

// ---------- 1. fnv KATs ----------
const fnvStrs = ['', 'smoke', 'anomaly-selftest', 'JEVG-GENESIS', 'gate/BIND|moment/TICK|gate/BIND',
  '\u2400/\u2400', 'gate/BIND\u223Cmoment/TICK', '\u2400/\u2400|\u2400/\u2400|circuit-boundary/LINK',
  'a\u2400b\u223Cc', 'readout/EFFECT', 'moment/TICK', 'circuit-boundary/LINK', 'view/VIEW',
  '00000000jevgarden', '\ud83d\ude00', 'ABC'];
// reference fnv1a32 (UTF-16 low-byte, same dialect) computed inline for KAT pinning
const fnv1a32 = (str) => { let h = 0x811c9dc5; for (let i = 0; i < str.length; i++) { h ^= str.charCodeAt(i) & 0xff; h = Math.imul(h, 0x01000193) >>> 0; } return h; };
wr('kat_fnv.json', canonicalJSON(fnvStrs.map((s) => ({ s: [...s].map((c) => c.codePointAt(0)), h64: fnv1a64(s).toString(16), h32: fnv1a32(s) }))));

// ---------- 2. LCG streams ----------
const lcgStream = (seed, nNext, nInt) => {
  const rng = new LCG(seed); const vals = []; for (let i = 0; i < nNext; i++) vals.push(fhex(rng.next()));
  const ints = []; const rng2 = new LCG(seed); const mods = [7, 64, 1000, 16, 2];
  for (let i = 0; i < nInt; i++) ints.push(rng2.int(mods[i % mods.length]));
  return { seed, vals, ints };
};
wr('kat_lcg.json', canonicalJSON([lcgStream('smoke', 300, 60), lcgStream('anomaly-selftest', 300, 60), lcgStream('00000000jevgarden', 50, 20)]));

// ---------- 3. lattice + contextCell ----------
const lattice = buildLattice();
wr('kat_lattice.json', canonicalJSON({ n: lattice.length, keys: lattice, ctxs: fnvStrs.slice(4, 13).map((s) => [s, contextCell(s)]) }));

// ---------- 4. qthe + hash features KATs ----------
const tok3 = ['circuit-boundary/LINK', 'gate/BIND', 'moment/TICK'];
wr('kat_qthe.json', canonicalJSON({
  packs: [...tok3, 'readout/EFFECT', '\u2400/\u2400', 'view/VIEW', 'forget/FORGET', 'proof/PROOF'].map((t) => [t, qthePack(t)]),
  feats: [tok3, ['\u2400/\u2400', '\u2400/\u2400', 'circuit-boundary/LINK'], ['gate/BIND', 'moment/TICK', 'gate/BIND']].map((ts) => ({ ts, f: qtheFeatures(ts) })),
}));
wr('kat_hashfeat.json', canonicalJSON([tok3, ['\u2400/\u2400', '\u2400/\u2400', 'circuit-boundary/LINK'], ['gate/BIND', 'moment/TICK', 'gate/BIND'], ['readout/EFFECT', 'view/VIEW', 'proof/PROOF']].map((ts) => {
  const v = hashFeatures(ts); const nz = []; for (let i = 0; i < HB; i++) if (v[i] !== 0) nz.push([i, fhex(v[i])]);
  return { ts, nz };
})));

// ---------- 5. js_number KATs (JSON.stringify dialect) ----------
const nums = [0, -0, 1, -1, 0.5, 1 / 3, 2 / 3, 1e21, 1e-7, 123456789012345678901234567890, 1e21 - 1, 9.007199254740993e15,
  1.7976931348623157e308, 5e-324, 2.2250738585072014e-308, 0.1, 0.2, 0.3, 0.30000000000000004, 1e-9, 1 + 1e-9,
  1152921504606846976, 0.9999999999999999, -12345.6789, 3.141592653589793, 12345678901234567890.5, 1 / 7, 1e6 * (1 / 3),
  2318, 1378, 1418, 9960, 2e-6, 1e-6, 123.456, 1e-21, 1e-1, 1e100, 123456789012345678901234.5];
wr('kat_jsnum.json', canonicalJSON(nums.map((x) => [fhex(x), JSON.stringify(x)])));

// ---------- 6. Math.exp KATs ----------
{
  const rng = new LCG('exp-kat'); const ins = [0, -0, 1, -1, 0.5, -0.5, 710, -745, -746, 1e-9, -1e-9];
  for (let i = 0; i < 4000; i++) ins.push((rng.next() - 0.5) * 80);
  for (let i = 0; i < 2000; i++) ins.push((rng.next() - 0.5) * 4);
  wr('kat_exp.json', canonicalJSON(ins.map((x) => [fhex(x), fhex(Math.exp(x))])));
}

// ---------- 7. smoke soil + weave v1 artifact + serve wire ----------
function smokeRows() {
  const rows = [];
  const rng = new LCG('smoke');
  for (let c = 0; c < 2; c++) {
    rows.push({ seq: rows.length, prev: '0', id: 'b' + c, kind: 'circuit-boundary', op: 'LINK', args: { name: 'fam' + c } });
    for (let i = 0; i < 30; i++) {
      const gate = c === 0 ? 'h' : 'cx';
      rows.push({ seq: rows.length, prev: 'x', id: 'g' + c + '_' + i, kind: 'gate', op: 'BIND', args: { op: gate, qubits: [0, 1] } });
      rows.push({ seq: rows.length, prev: 'x', id: 't' + c + '_' + i, kind: 'moment', op: 'TICK', args: { moment: i } });
      if (i % 5 === 4) rows.push({ seq: rows.length, prev: 'x', id: 'r' + c + '_' + i, kind: 'readout', op: 'EFFECT', args: { shots: 8 } });
    }
    rows.push({ seq: rows.length, prev: 'x', id: 'v' + c, kind: 'view', op: 'VIEW', args: {} });
  }
  void rng;
  return rows;
}
{
  const rows = smokeRows();
  const samples = makeSamples(rows);
  const rz = new Rhizome();
  grow(rz, samples);
  const w = compileWeave({ rhizome: rz, trainSamples: samples, evalSamples: samples.slice(0, 10), incumbent: null, weaveIndex: 1, notes: 'smoke weave' });
  const loaded = loadWeave(JSON.parse(JSON.stringify(w.artifact)));
  const out = serveJudge(loaded, { context: rows.slice(0, 3) }, { q1: { type: 'noul' }, q2: { type: 'choice', criteria: { opcode: true } } }, { kind: 'moment', op: 'TICK' });
  const s = rz.sense();
  wr('smoke_weave.json', canonicalJSON({
    nRows: rows.length, nSamples: samples.length,
    artifactCanonical: canonicalJSON(w.artifact), artifactSha: w.artifact.artifact_sha256,
    gateVerdict: w.gate.verdict, wire: JSON.stringify(out),
    journalTip: rz.journalTip(), journalLen: rz.journal.length,
    sense: { gamma: fhex(s.gamma), eta: fhex(s.eta), delta: fhex(s.delta), active: s.active, probOpen: fhex(s.prob_open) },
    verify: rz.verifyJournal(),
  }));
}

// ---------- 8. anomaly inject (selftest [adapter] battery) ----------
{
  const rows = Array.from({ length: 50 }, (_, i) => ({
    seq: i, prev: String(i), id: 'r' + i,
    kind: i % 3 === 0 ? 'moment' : 'gate',
    op: i % 3 === 0 ? 'TICK' : 'BIND',
    args: { op: 'h', qubits: [0] },
  }));
  const rng = new LCG('anomaly-selftest');
  const { rows: tr, flags } = injectAnomalies(rows, rng, { rate: 0.12 });
  wr('kat_anom.json', canonicalJSON({ in: rows, flags, out: tr }));
}

// ---------- 9. P-G5 soil: samples counts + trainHash full-precision weights ----------
const QCELLS = new URL('../../../quilt-qcells/receipts/ledgers/', import.meta.url).pathname;
const sp = splitLedgers(QCELLS);
const trainSamples = sp.train.flatMap((f) => makeSamples(loadLedger(QCELLS, f)));
const evalSamples = sp.eval.flatMap((f) => makeSamples(loadLedger(QCELLS, f)));
{
  const rz = new Rhizome();
  grow(rz, trainSamples);
  const hashM = trainHash(trainSamples);
  const Wx = hashM.W.map((w) => { const o = []; for (let i = 0; i < HB; i++) if (w[i] !== 0) o.push([i, fhex(w[i])]); return o; });
  const bx = Array.from(hashM.b, (x) => fhex(x));
  wr('pg5_weights.json', canonicalJSON({ train: trainSamples.length, eval: evalSamples.length, journalLen: rz.journal.length, tip: rz.journalTip(), W: Wx, b: bx }));
  // sense table canonical bytes at full growth (rides into gate 6 v2 core)
  wr('pg5_sensetable.json', canonicalJSON(rz.senseTable()).length >= 0 ? canonicalJSON(rz.senseTable()) : '');
  // qthe arm for gate-4-level checks
  const qm = (await import('../../src/heads.mjs')).trainQthe(trainSamples);
  wr('pg5_qthe.json', canonicalJSON({ nProto: qm.prototypes.length, protos: qm.prototypes.slice(0, 12), whNonzero: qm.wormhole.map((s, d) => [d, s]).filter(([, s]) => Object.keys(s).length > 0).slice(0, 20) }));
}

// ---------- 10. real-lane production walk (gates 7 + 8) ----------
// e_a12 protocol, capture subset: per-step default & A12 wire bytes, class, hits,
// escalations with top_p_micro (A13 organ replayed offline).
{
  const reloaded = JSON.parse(readFileSync(WV2, 'utf8'));

  const loadedDefault = loadWeave(reloaded);
  const QUESTIONS = { q1: { type: 'choice', criteria: { opcode: true } }, q2: { type: 'noul' } };
  const realLedgers = sp.all.map((f) => ({ name: f, rows: loadLedger(QCELLS, f) }));
  const micro = (x) => Math.round(x * 1e6);
  function samplesWithIdx(rows) {
    const out = [];
    for (let i = 0; i < rows.length; i++) {
      if (!OPS.includes(rows[i].op)) continue;
      out.push({ tokens: contextTokens(rows, i), ctx: contextStr(rows, i), label: rows[i].op, i, prevOp: rows[i - 1]?.op ?? null });
    }
    return out;
  }
  function loadHandleWithTable(fieldTable) {
    const h = loadWeave(JSON.parse(canonicalJSON({ ...reloaded, arms: { ...reloaded.arms, field: fieldTable } })));
    h.freshAware = true;
    return h;
  }
  const lines = [];
  let nSteps = 0, defHit = 0, awHit = 0, escDef = 0, escAw = 0, nExact = 0, nFallback = 0;
  const signals = [];
  for (const { name, rows } of realLedgers) {
    const samples = samplesWithIdx(rows);
    const walkRz = new Rhizome();
    for (let k = 0; k < samples.length; k++) {
      const s = samples[k], i = s.i;
      const liveTable1 = walkRz.senseTable();
      const liveBytesA = canonicalJSON(liveTable1);
      const handleAw = loadHandleWithTable(JSON.parse(liveBytesA));
      const ctxSlice = rows.slice(Math.max(0, i - K), i);
      const outDef = serveJudge(loadedDefault, { context: ctxSlice }, QUESTIONS);
      const outAw = serveJudge(handleAw, { context: ctxSlice }, QUESTIONS);
      const exact = handleAw.field.observed.has(s.ctx);
      const td = outDef.answers.q1.choice === s.label ? 1 : 0;
      const ta = outAw.answers.q1.choice === s.label ? 1 : 0;
      nSteps++; defHit += td; awHit += ta;
      if (outDef.escalate) escDef++; if (outAw.escalate) escAw++;
      if (exact) nExact++; else nFallback++;
      if (outAw.escalate) signals.push({ ledger: name, k, i, exactCtx: exact, top_p_micro: micro(outAw.answers.q1.confidence) });
      lines.push(JSON.stringify({ L: name, k, i, lab: s.label, ex: exact ? 1 : 0, hd: td, ha: ta, ed: outDef.escalate ? 1 : 0, ea: outAw.escalate ? 1 : 0, d: JSON.stringify(outDef), a: JSON.stringify(outAw) }));
      walkRz.deform(s.ctx, { gamma: 0, tag: 'stream' });
      walkRz.observe(s.ctx, s.label, { source: 'receipt' });
    }
    const rzFull = new Rhizome();
    grow(rzFull, samples);
    if (canonicalJSON(rzFull.senseTable()) !== canonicalJSON(walkRz.senseTable())) { console.error('continuity fail', name); process.exit(2); }
  }
  wr('walk_wire.jsonl', lines.join('\n') + '\n');
  // A13 organ replay: cap 32, arrival order
  const organ = makeEscalationBudget(32);
  const granted = [], refused = [];
  for (const sg of signals) { if (organ.grant(true)) granted.push(sg); else refused.push(sg); }
  const mean = (rs) => rs.reduce((a, r) => a + r.top_p_micro, 0) / rs.length;
  const median = (rs) => { const v = rs.map((r) => r.top_p_micro).sort((a, b) => a - b); const m = v.length >> 1; return v.length % 2 ? v[m] : (v[m - 1] + v[m]) / 2; };
  wr('walk_meta.json', canonicalJSON({
    steps: nSteps, defHit, awHit, escDef, escAw, exact: nExact, fallback: nFallback,
    signals: signals.length, grantedMicro: micro(mean(granted)), refusedMicro: micro(mean(refused)), allMicro: micro(mean(signals)),
    medGranted: median(granted), medRefused: median(refused),
    grantedClass: { exact: granted.filter((r) => r.exactCtx).length, fallback: granted.filter((r) => !r.exactCtx).length },
    refusedClass: { exact: refused.filter((r) => r.exactCtx).length, fallback: refused.filter((r) => !r.exactCtx).length },
    grantedSignals: granted.map((r) => [r.ledger, r.k, r.top_p_micro, r.exactCtx ? 1 : 0]),
    organ: { cap: organ.cap, spent: organ.spent, refused: organ.refused, reason: organ.reason },
  }));
  console.log(`walk: steps=${nSteps} defHit=${defHit} awHit=${awHit} esc=${escDef}/${escAw} exact=${nExact} fb=${nFallback} signals=${signals.length}`);
}

// ---------- 11. eval-slice + opt-in arm wires (A7/A9/A10/A8 branches, gate 8 support) ----------
{
  const reloaded = JSON.parse(readFileSync(WV2, 'utf8'));
  const QUESTIONS = { q1: { type: 'choice', criteria: { opcode: true } }, q2: { type: 'noul' } };
  const evalLedgers = sp.eval.map((f) => ({ name: f, rows: loadLedger(QCELLS, f) }));
  const mk = (mut) => { const j = JSON.parse(canonicalJSON(reloaded)); mut(j); return loadWeave(j); };
  const hEv = mk((j) => { j.hyper.fresh = { fresh_everywhere: true }; });
  const hFr = mk((j) => { j.hyper.fresh = { serve_with_fresh: true }; });
  const hH8 = mk((j) => { j.hyper.ens3 = { ...j.hyper.ens3, hardness_gate: true }; });
  const hF3 = mk((j) => { j.hyper.ens3 = { ...j.hyper.ens3, serve_with_field: true }; });
  const hA12 = mk((j) => { j.hyper.fresh = { fresh_everywhere_fallback_aware: true }; });
  const lines = [];
  for (const [tag, h] of [['ev', hEv], ['fr', hFr], ['h8', hH8], ['f3', hF3], ['a12', hA12]]) {
    for (const l of evalLedgers) for (const s of makeSamples(l.rows)) {
      const i = l.rows.findIndex((r) => r.seq === s.rowSeq);
      const out = serveJudge(h, { context: l.rows.slice(Math.max(0, i - K), i) }, QUESTIONS);
      lines.push(tag + '|' + l.name + '|' + s.ctx + '|' + JSON.stringify(out));
    }
  }
  wr('eval_branches.txt', lines.join('\n') + '\n');
}
console.log('capture done');
