import { readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { acquire, stateDir } from './store.mjs';
import { fresh, requestStop, runSession, save, status } from './session.mjs';
import { fixture, mock } from './fixture.mjs';
import { probe } from './providers/probe.mjs';

const root = process.cwd();
const [command, option, ...extra] = process.argv.slice(2);
const print = value => console.log(JSON.stringify(value, null, 2));

async function smoke(live) {
  const unlock = acquire(root, 'controller');
  let s, data;
  try {
    const prior = status(root);
    if (prior?.status === 'running') throw Error('recovery-required');
    s = fresh(live ? 'smoke-live' : 'smoke');
    s.completed = prior?.completed ?? [];
    s.halted = prior?.halted ?? [];
    save(root, s, 'started');
    data = fixture();
    const stop = () => existsSync(join(stateDir(root), 'stop-' + s.id));
    let correction = false;
    const result = await runSession(data.root, data.config, mock((task, report) => {
      if (stop()) throw Error('cancelled');
      if (task.role === 'code-reviewer' && !task.cycle) {
        report.status = 'changes';
        report.findings = ['Revise the synthetic guide'];
      }
      if (task.kind === 'correction') correction = task.reports.at(-1).findings[0] === 'Revise the synthetic guide';
    }));
    s.synthetic = result;
    if (stop()) throw Error('cancelled');
    if (result.status !== 'awaiting-founder' || !result.jobs[0].commit || !correction) throw Error('mock-failed');
    if (live) {
      // Probe every distinct provider assigned a role, so a Claude adapter is verified too.
      const roles = JSON.parse(readFileSync(new URL('./autonomous.json', import.meta.url), 'utf8')).roles;
      s.live = [];
      for (const name of [...new Set(Object.values(roles))].sort()) {
        s.assignments++;
        const result = await probe(stop, name);
        s.live.push(result);
        s.tokens += result.tokens;
      }
    }
    s.status = 'passed';
  } catch (error) {
    if (!s) throw error;
    s.status = 'stopped';
    s.reason = /^(provider-[a-z]+|probe-failed|mock-failed|cancelled|deadline|launch-failed|termination-unconfirmed)$/.test(error.message)
      ? error.message : 'smoke-error';
  } finally {
    try {
      if (s) { s.finished = new Date().toISOString(); save(root, s, 'finished', { status: s.status }); }
      data?.cleanup();
    } finally { unlock(); }
  }
  return s;
}

async function main() {
  if (extra.length || (option && !(command === 'smoke' && option === '--live'))) throw Error('usage');
  if (command === 'stop') return print({ status: requestStop(root) });
  if (command === 'status') return print(status(root) ?? { status: 'idle' });
  process.on('SIGINT', () => requestStop(root));
  process.on('SIGTERM', () => requestStop(root));
  let result;
  if (command === 'run') {
    let config;
    try { config = JSON.parse(readFileSync(new URL('./autonomous.json', import.meta.url), 'utf8')); }
    catch { config = null; }
    result = await runSession(root, config);
  } else if (command === 'smoke') result = await smoke(option === '--live');
  else throw Error('usage');
  print({ status: result.status, reason: result.reason, live: result.live,
    synthetic: result.synthetic?.status, report: '.invariant-agents/' + result.id + '.json' });
  if (result.status === 'stopped') process.exitCode = 1;
}

main().catch(error => {
  print({ status: 'error', reason: ['usage', 'already-running', 'recovery-required'].includes(error.message)
    ? error.message : 'controller-unavailable' });
  process.exitCode = 2;
});
