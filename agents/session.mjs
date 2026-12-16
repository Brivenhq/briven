import { randomUUID, createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { environment, execute } from './process.mjs';
import { acquire, stateDir, withStore } from './store.mjs';
import { capture, verifyCheckpoint } from './checkpoint.mjs';
import { cancel, checked, current, reply, start } from './workflow.mjs';
import { apply, authorize, packet, validateReport } from './policy.mjs';
import { adapter } from './providers/standalone.mjs';
import { clean, commit, verify } from './verification.mjs';

const hash = data => createHash('sha256').update(JSON.stringify(data)).digest('hex');
const iso = () => new Date().toISOString();
const read = (root, name) => withStore(root, store => store.read(name));
export const status = root => read(root, 'session');
const signal = (root, id) => join(stateDir(root), 'stop-' + id);

export function requestStop(root) {
  const s = status(root);
  if (s?.status !== 'running') return 'idle';
  if (!/^[a-f0-9-]{36}$/.test(s.id)) throw Error('invalid-session');
  try { writeFileSync(signal(root, s.id), 'stop', { flag: 'wx' }); }
  catch (error) { if (error.code !== 'EEXIST') throw error; }
  return 'stop-requested';
}

export function save(root, session, event, details = {}) {
  session.logs.push({ time: iso(), event, ...details });
  session.updated = iso();
  withStore(root, store => {
    store.save(session.id, session);
    store.save('session', session);
  });
}

export function fresh(mode) {
  return { id: randomUUID(), mode, started: iso(), status: 'running', assignments: 0,
    tokens: 0, completed: [], halted: [], logs: [], jobs: [], phase: 'ready' };
}

function stopped(root, s) {
  return existsSync(signal(root, s.id));
}

function reason(error) {
  const categories = ['cancelled', 'deadline', 'context-limit', 'provider-limit', 'provider-exit',
    'provider-login', 'provider-format', 'launch-failed', 'termination-unconfirmed', 'output-limit',
    'assignment-limit', 'token-limit', 'invalid-report', 'invalid-finding', 'unauthorized-edit',
    'read-only', 'invalid-config', 'invalid-approval', 'roadmap-boundary', 'protected-path',
    'no-scoped-change', 'git-failed', 'index-drift', 'unverified', 'post-commit-drift',
    'dirty-worktree', 'drift', 'reconciliation-required', 'other-workflow', 'check-unavailable',
    'agent-blocked', 'correction-limit', 'task-limit', 'provider-unavailable', 'approval-halted',
    'job-compile-failed', 'job-launch-failed', 'test-drift', 'checkpoint-or-check-error'];
  return categories.includes(error?.message) ? error.message : 'controller-error';
}

// Layout is mechanical, so the controller applies rustfmt to authored Rust files instead of
// asking agents to reproduce it by hand. It runs before the snapshot, so reviewers see the
// formatted bytes. Failures are ignored: the fmt check then reports them as usual.
export function rustfmtBinary() {
  if (process.platform !== 'win32') return 'rustfmt';
  return join(process.env.USERPROFILE ?? '', '.cargo', 'bin', 'rustfmt.exe');
}

export async function formatRust(root, paths, controls, exe = rustfmtBinary()) {
  const files = paths.filter(path => path.endsWith('.rs'));
  if (!files.length) return;
  try {
    await execute(exe, ['--edition', '2021', '--', ...files], { ...controls, cwd: root,
      env: environment(), deadline: Math.min(controls.deadline, Date.now() + 60000) });
  } catch (error) {
    if (['cancelled', 'deadline'].includes(error.message)) throw error;
  }
}

export async function runSession(root, config, providers = adapter, onBoundary = () => {}) {
  const release = acquire(root, 'controller');
  let s, active;
  try {
    const previous = status(root);
    const recovering = previous?.status === 'running';
    s = recovering ? previous : fresh('autonomous');
    if (recovering && previous.mode !== 'autonomous') throw Error('reconciliation-required');
    const roadmap = readFileSync(join(root, 'docs/ROADMAP.md'), 'utf8');
    const fingerprint = hash([config, roadmap]);
    if (!recovering) {
      s.completed = previous?.completed ?? [];
      s.halted = previous?.halted ?? [];
      s.fingerprint = fingerprint;
      save(root, s, 'started');
    } else {
      if (s.fingerprint !== fingerprint || s.phase !== 'ready') throw Error('reconciliation-required');
      save(root, s, 'resumed');
    }
    authorize(config, roadmap);
    s.deadline = Date.parse(s.started) + config.minutes * 60000;
    s.limits = { minutes: config.minutes, assignments: config.maxAssignments, tokens: config.maxTokens };
    const controls = { deadline: s.deadline, stopped: () => stopped(root, s) };
    function guard() {
      if (controls.stopped()) throw Error('cancelled');
      if (Date.now() >= s.deadline) throw Error('deadline');
    }
    for (const job of config.approvals) {
      if (s.completed.includes(job.id)) continue;
      if (s.halted.includes(job.id)) throw Error('approval-halted');
      guard();
      if (s.active) {
        active = current(root);
        if (active.runId !== s.active || s.jobs.at(-1).id !== job.id) throw Error('reconciliation-required');
      } else {
        if (read(root, 'current')?.status === 'running') throw Error('other-workflow');
        if (!clean(root)) throw Error('dirty-worktree');
        // A normal sequence costs six calls, plus up to three to repair and re-review.
        // Tooling policy permits only documentation edits. Avoid dispatching two
        // empty author assignments when the queue has no room for a repair.
        const remaining = config.approvals.filter(item => !s.completed.includes(item.id)).length;
        const docsOnly = job.milestone === 'tooling' &&
          config.maxAssignments - s.assignments < remaining * 6 + 3;
        active = start(root, { ...job, docsOnly, maxTasks: 15, minutes: config.minutes }, 'standalone');
        s.active = active.runId;
        s.jobs.push({ ...job, runId: active.runId, head: active.head, reports: [], baseline: active.digest });
        save(root, s, 'milestone-start', { id: job.id });
      }
      const record = s.jobs.at(-1);
      const baseline = withStore(root, store => {
        verifyCheckpoint(store, { head: record.head, digest: record.baseline, files: job.files });
        return store.read(record.baseline);
      });
      while (active.status === 'running') {
        guard();
        const cp = capture(root, job.files);
        if (cp.digest !== active.digest) throw Error('drift');
        if (active.checking) {
          s.phase = 'checking';
          save(root, s, 'checks-start');
          const evidence = await verify(root, job, controls);
          guard();
          active = checked(root, active.runId, evidence);
          s.phase = 'ready';
          save(root, s, 'checks-complete', { evidence, digest: cp.digest });
          continue;
        }
        if (s.assignments >= config.maxAssignments) throw Error('assignment-limit');
        if (s.tokens >= config.maxTokens) throw Error('token-limit');
        const task = active.task;
        const name = config.roles[task.role];
        const request = packet(root, task, cp, baseline, record.reports);
        const provider = providers(name);
        if (provider.name !== name) throw Error('provider-unavailable');
        onBoundary(s);
        guard();
        s.assignments++;
        s.phase = 'dispatch';
        save(root, s, 'assigned', { task: task.id, provider: name, role: task.role, cycle: task.cycle });
        const { report, tokens } = await provider.delegate(structuredClone(request), {
          ...controls, deadline: Math.min(s.deadline, Date.now() + config.providerSeconds * 1000) });
        guard();
        if (!Number.isSafeInteger(tokens) || tokens < 0) throw Error('provider-format');
        s.tokens += tokens;
        if (s.tokens > config.maxTokens) throw Error('token-limit');
        validateReport(request, report);
        if (capture(root, job.files).digest !== cp.digest) throw Error('drift');
        const actor = name + '/' + randomUUID();
        const { id, status: verdict, summary, findings, edits } = report;
        record.reports.push({ id, actor, role: task.role, kind: request.kind, cycle: task.cycle,
          status: verdict, summary, findings, files: edits.map(e => e.path), tokens });
        guard();
        apply(root, edits);
        await formatRust(root, edits.map(edit => edit.path), controls);
        active = reply(root, { id, actor, status: verdict, summary });
        record.cycles = active.cycles;
        record.digest = active.digest;
        s.phase = 'ready';
        save(root, s, 'reported', { id, verdict, digest: active.digest });
      }
      if (active.status !== 'awaiting-founder') throw Error(active.reason);
      guard();
      s.phase = 'commit';
      save(root, s, 'commit-start', { digest: active.digest });
      record.commit = commit(root, job, active, guard);
      s.completed.push(job.id);
      s.active = null;
      active = null;
      s.phase = 'ready';
      save(root, s, 'committed', { id: job.id, commit: record.commit });
    }
    s.status = s.jobs.length ? 'awaiting-founder' : 'idle';
    s.reason = s.jobs.length ? 'approved-queue-complete' : 'no-pending-approvals';
  } catch (error) {
    if (!s) throw error;
    s.status = 'stopped';
    s.reason = reason(error);
    if (s.active) {
      s.halted ??= [];
      s.halted.push(s.jobs.at(-1).id);
      if (read(root, 'current')?.runId === s.active) cancel(root);
    }
  } finally {
    try {
      if (s) {
        s.finished = iso();
        save(root, s, 'finished', { status: s.status, reason: s.reason });
      }
    } finally { release(); }
  }
  return s;
}
