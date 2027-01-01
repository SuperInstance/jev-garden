// bench_js.mjs — Node-22/24 baseline for the PREREGISTERED Lane B bench list
// (QB6 §4.1 + §5.2): B1 trainHash P-G5 (1159x12), B2 journal append (1e5 rows),
// B3 serve v1 walk (1418 judged-free default calls), B4 hashFeatures 1e6,
// B5 deform+observe 1e5 mixed. Warmup 3, measure 11, median ms. Run from repo root.
import { Rhizome } from '../../src/field.mjs';
import { trainHash } from '../../src/heads.mjs';
import { hashFeatures } from '../../src/features.mjs';
import { grow, compileWeaveV2 } from '../../src/weaver.mjs';
import { loadWeave, judge } from '../../src/serve.mjs';
import { splitLedgers, loadLedger, makeSamples } from '../../adapters/qcells.mjs';

const QCELLS = new URL('../../../quilt-qcells/receipts/ledgers/', import.meta.url).pathname;
const sp = splitLedgers(QCELLS);
const trainSamples = sp.train.flatMap((f) => makeSamples(loadLedger(QCELLS, f)));
const evalSamples = sp.eval.flatMap((f) => makeSamples(loadLedger(QCELLS, f)));

const median = (a) => { const v = [...a].sort((x, y) => x - y); const m = v.length >> 1; return v.length % 2 ? v[m] : (v[m - 1] + v[m]) / 2; };
function bench(name, fn) {
  for (let i = 0; i < 3; i++) fn();
  const ts = [];
  for (let i = 0; i < 11; i++) { const t0 = process.hrtime.bigint(); fn(); ts.push(Number(process.hrtime.bigint() - t0) / 1e6); }
  console.log(name + '\t' + median(ts).toFixed(2));
}

bench('B1 trainHash', () => { trainHash(trainSamples); });

bench('B2 journalAppend', () => {
  const rz = new Rhizome();
  for (let i = 0; i < 1e5; i++) rz.deform('ctx/' + (i % 7919) + '|' + i, { gamma: (i % 17) / 16, tag: 'bench' });
  if (rz.journal.length !== 1e5) throw new Error('bench journal');
});

{
  const rz = new Rhizome();
  grow(rz, trainSamples);
  const { artifact } = compileWeaveV2({ rhizome: rz, trainSamples, evalSamples, weaveIndex: 2, notes: 'bench' });
  const loaded = loadWeave(JSON.parse(JSON.stringify(artifact)));
  const QUESTIONS = { q1: { type: 'choice', criteria: { opcode: true } }, q2: { type: 'noul' } };
  const realLedgers = sp.all.map((f) => ({ rows: loadLedger(QCELLS, f) }));
  const walk = [];
  for (const l of realLedgers) {
    for (let i = 0; i < l.rows.length; i++) {
      const row = l.rows[i];
      const labels = ['LINK','BIND','TICK','EFFECT','VIEW','FORGET','PROOF'];
      if (!labels.includes(row.op)) continue;
      walk.push(l.rows.slice(Math.max(0, i - 3), i));
    }
  }
  bench('B3 serveWalk1418', () => { for (const ctxRows of walk) judge(loaded, { context: ctxRows }, QUESTIONS); });
}

{
  const toks = ['circuit-boundary/LINK', 'gate/BIND/h', 'moment/TICK'].map((t) => t);
  bench('B4 hashFeatures1e6', () => { for (let i = 0; i < 1e5; i++) hashFeatures(toks); });
}

bench('B5 deformObserve1e5', () => {
  const rz = new Rhizome();
  for (let i = 0; i < 5e4; i++) {
    rz.deform('c' + (i % 3001), { gamma: (i % 11) / 10, tag: 'bench' });
    rz.observe('c' + (i % 3001), ['LINK','BIND','TICK','EFFECT','VIEW','FORGET','PROOF'][i % 7], { source: 'receipt' });
  }
});
console.log('node', process.version, 'done');
