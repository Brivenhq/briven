import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { capture, verifyCheckpoint } from './checkpoint.mjs';
import { checks } from './checks.mjs';
import { workflowStore as withStore } from './store.mjs';

export const roles = Object.freeze(['lead-architect', 'software-engineer', 'testing-engineer',
  'documentation-engineer', 'code-reviewer', 'security-reviewer']);
const reviewer = role => roles.slice(4).includes(role);
const label = value => typeof value === 'string' && /^[\w./-]{1,100}$/.test(value);
const note = value => typeof value === 'string' && value.trim() && value.length <= 1200
  && !/[\x00-\x1f\x7f]/.test(value);
const expired = s => Date.now() >= s.deadline;

function finish(s, status, reason) {
  s.status = status;
  s.reason = reason;
  s.pending = null;
}
function stop(s, reason) {
  finish(s, 'stopped', reason);
}

function assign(s, role) {
  if (expired(s)) return stop(s, 'deadline');
  if (s.used >= s.maxTasks) return stop(s, 'task-limit');
  s.used++;
  s.pending = { id: randomUUID(), role, cycle: s.cycles, digest: s.digest };
}

function view(s) {
  const { runId, status, reason, milestone, cycles, used, maxTasks, deadline, provider,
    head, digest, goal, files, events, memory } = s;
  const result = { runId, status, reason, milestone, cycles, used, maxTasks, deadline,
    provider, head, digest, events, checking: s.checking };
  if (s.pending) {
    const role = s.pending.role;
    if (!roles.includes(role)) throw Error('Invalid role');
    const prompt = readFileSync(new URL('./prompts/' + role + '.md', import.meta.url), 'utf8');
    result.task = { ...s.pending, runId, milestone, goal, files, head, deadline, prompt,
      context: reviewer(role) ? events.filter(e => e.checks && e.digest === digest).slice(-1) : events,
      memory: reviewer(role) ? [] : memory };
  }
  return result;
}

function snapshot(root, store, s) {
  const cp = capture(root, s.files);
  if (s.head && s.head !== cp.head) throw Error('HEAD changed');
  if (cp.digest !== s.digest) store.save(cp.digest, cp);
  return cp;
}

export function start(root, plan, provider = 'codex') {
  const { milestone, goal, files, maxTasks = 15, minutes = 30 } = plan;
  const standalone = provider === 'standalone';
  if (!['tooling', 'M0', 'M1', 'M2', 'M3'].includes(milestone) || !note(goal) ||
      !label(provider) || !Number.isInteger(maxTasks) || maxTasks < 1 || maxTasks > 20 ||
      !Number.isInteger(minutes) || minutes < 1 || minutes > (standalone ? 480 : 60)) throw Error('Invalid plan');
  return withStore(root, store => {
    const prior = store.read('current');
    if (prior?.status === 'running') throw Error('Run already active');
    const s = { runId: randomUUID(), status: 'running', milestone, goal, files,
      docsOnly: standalone && milestone === 'tooling' && plan.docsOnly === true,
      provider, maxTasks, used: 0, cycles: 0, deadline: Date.now() + minutes * 60000,
      events: [], memory: [] };
    const cp = snapshot(root, store, s);
    s.head = cp.head;
    s.digest = cp.digest;
    s.events.push({ baseline: cp.digest });
    if (prior) {
      store.save(prior.runId, prior);
      s.memory = [...prior.memory, { milestone: prior.milestone, goal: prior.goal,
        status: prior.status, reason: prior.reason, head: prior.head,
        plan: prior.events.find(e => e.role === roles[0])?.summary }].slice(-5);
    }
    assign(s, roles[0]);
    store.save('current', s);
    return view(s);
  });
}

function repair(s) {
  if (s.cycles >= 3) return stop(s, 'correction-limit');
  s.cycles++;
  assign(s, 'software-engineer');
}

function verify(root, store, s) {
  // Reserve the check before invoking it. A crash must not silently replay tests.
  s.pending = null;
  if (s.provider === 'standalone') {
    s.checking = true;
    return;
  }
  store.save('current', s);
  recordChecks(root, s, checks(root, s.milestone, s.deadline));
}

function recordChecks(root, s, evidence) {
  s.checking = false;
  s.events.push({ checks: evidence, digest: s.digest, cycle: s.cycles });
  if (expired(s)) return stop(s, 'deadline');
  if (capture(root, s.files).digest !== s.digest) return stop(s, 'test-drift');
  if (evidence.status === 'blocked') return stop(s, 'check-unavailable');
  if (evidence.status === 'changes') return repair(s);
  if (evidence.status !== 'pass' || !evidence.results.length ||
      evidence.results.some(result => result.exit !== 0)) return stop(s, 'invalid-evidence');
  assign(s, 'code-reviewer');
}

function advance(root, store, s, answer) {
  const { role, id } = s.pending;
  if (answer?.id !== id || !label(answer.actor) || !note(answer.summary) ||
      !['pass', 'blocked', 'changes'].includes(answer.status) ||
      (answer.status === 'changes' && !reviewer(role))) return stop(s, 'invalid-reply');
  if (reviewer(role) && s.events.some(e => e.actor === answer.actor)) {
    return stop(s, 'reviewer-reused');
  }
  const cp = snapshot(root, store, s);
  if ((reviewer(role) || role === roles[0]) && cp.digest !== s.digest) {
    return stop(s, 'read-only-drift');
  }
  s.digest = cp.digest;
  const { actor, status, summary } = answer;
  s.events.push({ id, actor, role, status, summary, cycle: s.cycles, digest: s.digest });
  if (status === 'blocked') return stop(s, 'agent-blocked');
  if (status === 'changes') return repair(s);
  if (role === 'lead-architect' && s.docsOnly) return assign(s, 'documentation-engineer');
  if (role === 'documentation-engineer' || (role === 'software-engineer' && s.cycles)) {
    return verify(root, store, s);
  }
  if (role === 'security-reviewer') {
    return finish(s, 'awaiting-founder', 'checks-and-reviews-passed');
  }
  assign(s, roles[roles.indexOf(role) + 1]);
}

function update(root, action, expectedRun) {
  return withStore(root, store => {
    const s = store.read('current');
    if (!s) throw Error('No run');
    if (expectedRun !== undefined && s.runId !== expectedRun) throw Error('Run replaced');
    if (s.status === 'running') {
      try {
        if (expired(s)) stop(s, 'deadline');
        else if (!s.pending && !s.checking) stop(s, 'interrupted-check');
        else {
          verifyCheckpoint(store, s);
          action(store, s);
        }
        if (expired(s)) stop(s, 'deadline');
      } catch {
        stop(s, 'checkpoint-or-check-error');
      }
      store.save('current', s);
    }
    return view(s);
  });
}

export const current = root => update(root, () => {});
export const cancel = root => update(root, (_, s) => stop(s, 'cancelled'));
export const reply = (root, answer) => update(root, (store, s) => advance(root, store, s, answer));

export function checked(root, runId, evidence) {
  return update(root, (_, s) => {
    if (s.provider !== 'standalone' || !s.checking) return stop(s, 'unexpected-check');
    recordChecks(root, s, evidence);
  }, runId);
}

// Trusted adapters receive only the assignment, never the checkpoint file contents.
export async function run(root, plan, provider) {
  if (!label(provider?.name) || typeof provider.delegate !== 'function') throw Error('Invalid provider');
  let state = start(root, plan, provider.name);
  while (state.task) {
    const controller = new AbortController();
    let timer, answer;
    try {
      answer = await Promise.race([
        provider.delegate(state.task, controller.signal),
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(Error('deadline')), state.deadline - Date.now());
        })
      ]);
    } catch {
      controller.abort();
      return update(root, (_, s) => stop(s, 'provider-error'), state.runId);
    } finally {
      clearTimeout(timer);
    }
    state = update(root, (store, s) => advance(root, store, s, answer), state.runId);
  }
  return state;
}
