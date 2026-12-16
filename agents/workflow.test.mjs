import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { cancel, current, run, start as begin } from './workflow.mjs';

function fixture(t, testSource) {
  const base = resolve(tmpdir());
  const root = mkdtempSync(join(base, 'invariant-workflow-'));
  t.after(() => {
    assert.equal(dirname(root), base);
    assert.ok(basename(root).startsWith('invariant-workflow-'));
    rmSync(root, { recursive: true, maxRetries: 3 });
  });
  const git = (...args) => execFileSync('git', args, {
    cwd: root, encoding: 'utf8', windowsHide: true,
    env: { ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^GIT_/i.test(key))),
      GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
      GIT_CONFIG_NOSYSTEM: '1' },
  }).trim();
  const sample = join(root, 'sample.txt');
  const write = value => writeFileSync(sample, value);
  mkdirSync(join(root, 'agents'));
  writeFileSync(join(root, '.gitignore'), '.invariant-agents/\n');
  writeFileSync(join(root, 'agents', 'sample.test.mjs'), testSource ?? `
    import { readFileSync } from 'node:fs';
    import assert from 'node:assert/strict';
    import test from 'node:test';
    test('sample is valid', () => {
      assert.ok(readFileSync('sample.txt', 'utf8').startsWith('valid'));
    });
  `);
  write('valid baseline');
  git('init', '-q');
  git('add', '.gitignore', 'agents/sample.test.mjs', 'sample.txt');
  git('-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid',
    'commit', '-qm', 'Test fixture');
  const head = git('rev-parse', 'HEAD');
  const tasks = [];
  const start = (respond = () => ({}), maxTasks = 20) => run(root, {
    milestone: 'tooling', goal: 'Update the sample', files: ['sample.txt'], maxTasks,
  }, {
    name: 'fixture',
    async delegate(task) {
      tasks.push(task);
      if (task.role === 'software-engineer') write('valid update ' + task.cycle);
      return {
        id: task.id, actor: 'agent-' + tasks.length, status: 'pass', summary: 'Fixture work',
        ...respond(task),
      };
    },
  });
  return { root, git, head, tasks, start, write, sample };
}

test('a failing local test triggers repair before founder review and leaves HEAD and index alone', async t => {
  const { git, head, tasks, start, write, sample } = fixture(t);
  const result = await start(task => {
    if (task.role === 'software-engineer' && task.cycle === 0) write('broken');
  });
  assert.equal(result.status, 'awaiting-founder');
  assert.equal(result.cycles, 1);
  assert.equal(readFileSync(sample, 'utf8'), 'valid update 1');
  assert.equal(git('rev-parse', 'HEAD'), head);
  assert.equal(git('diff', '--cached', '--name-only'), '');
  assert.equal(new Set(tasks.map(task => task.id)).size, tasks.length);
  assert.deepEqual(new Set(tasks.map(task => task.role)), new Set([
    'lead-architect', 'software-engineer', 'testing-engineer', 'documentation-engineer',
    'code-reviewer', 'security-reviewer',
  ]));
});

test('an empty test file stops the workflow before review', async t => {
  const { tasks, start } = fixture(t, '');
  const result = await start();
  assert.equal(result.status, 'stopped');
  assert.equal(result.reason, 'check-unavailable');
  assert.equal(result.events.at(-1).checks.results[0].exit, 0);
  assert.ok(!tasks.some(task => task.role.endsWith('-reviewer')));
});

test('review findings invalidate earlier approvals and trigger a new review pair', async t => {
  const { tasks, start } = fixture(t);
  const result = await start(task => {
    if (task.role === 'security-reviewer' && task.cycle === 0) {
      return { status: 'changes', summary: 'Update the sample again' };
    }
  });
  assert.equal(result.status, 'awaiting-founder');
  assert.equal(result.cycles, 1);
  for (const role of ['software-engineer', 'code-reviewer', 'security-reviewer']) {
    assert.ok(tasks.some(task => task.role === role && task.cycle === 1), role);
  }
});

test('persistent test failures stop after the initial attempt and three repairs', async t => {
  const { tasks, start, write } = fixture(t);
  const result = await start(task => {
    if (task.role === 'software-engineer') write('broken ' + task.cycle);
  });
  assert.equal(result.status, 'stopped');
  assert.equal(result.cycles, 3);
  assert.deepEqual(tasks.filter(task => task.role === 'software-engineer').map(task => task.cycle),
    [0, 1, 2, 3]);
});

for (const [reason, response] of [
  ['blocked agent', { status: 'blocked' }],
  ['stale task id', { id: 'stale' }],
]) {
  test(reason + ' stops delegation immediately', async t => {
    const { tasks, start } = fixture(t);
    const result = await start(() => response);
    assert.equal(result.status, 'stopped');
    assert.equal(tasks.length, 1);
  });
}

test('the task limit prevents additional dispatch', async t => {
  const { tasks, start } = fixture(t);
  const result = await start(undefined, 1);
  assert.equal(result.status, 'stopped');
  assert.equal(tasks.length, 1);
});

test('a software engineer cannot approve their own work', async t => {
  const { tasks, start } = fixture(t);
  const result = await start(task => {
    if (['software-engineer', 'code-reviewer'].includes(task.role)) return { actor: 'author' };
  });
  assert.equal(tasks.at(-1).role, 'code-reviewer');
  assert.equal(result.status, 'stopped');
});

test('even a passing change during review invalidates the tested snapshot', async t => {
  const { tasks, start, write } = fixture(t);
  const result = await start(task => {
    if (task.role === 'code-reviewer') write('valid but untested');
  });
  assert.equal(tasks.at(-1).role, 'code-reviewer');
  assert.equal(result.status, 'stopped');
});

test('PowerShell entry point resumes, reserves once, cancels and carries bounded memory', t => {
  const { root } = fixture(t);
  const cli = (code, ...args) => {
    const result = spawnSync(process.execPath, [fileURLToPath(new URL('./cli.mjs', import.meta.url)), ...args],
      { cwd: root, encoding: 'utf8', windowsHide: true });
    assert.equal(result.status, code, result.stderr);
    return code === 2 ? result.stderr : JSON.parse(result.stdout);
  };
  const args = ['start', 'tooling', 'Review scoped sample', 'sample.txt'];
  const first = cli(0, ...args);
  assert.equal(first.task.id, cli(0, 'status').task.id);
  assert.match(cli(2, ...args), /already active/);
  const next = cli(0, 'reply', first.task.id, 'architect-1', 'pass', 'Plan sample change');
  assert.equal(next.task.role, 'software-engineer');
  assert.equal(next.used, 2);
  assert.equal(cli(1, 'stop').reason, 'cancelled');
  const again = cli(0, ...args);
  assert.equal(again.task.memory[0].plan, 'Plan sample change');
  assert.equal(again.task.memory[0].status, 'stopped');
  assert.equal(cli(1, 'reply', first.task.id, 'old', 'pass', 'Replay').reason, 'invalid-reply');
});

test('timeouts and provider failures cannot advance or leak diagnostics', async t => {
  const { root } = fixture(t);
  const plan = { milestone: 'tooling', goal: 'Check', files: ['sample.txt'] };
  const result = await run(root, plan, { name: 'fixture', async delegate() { throw Error('private detail'); } });
  assert.equal(result.reason, 'provider-error');
  assert.ok(!JSON.stringify(result).includes('private detail'));
  const pending = begin(root, plan);
  t.mock.method(Date, 'now', () => pending.deadline);
  assert.equal(current(root).reason, 'deadline');
});

for (const damage of ['missing', 'corrupted']) {
  test('a ' + damage + ' active checkpoint stops resume before dispatch', t => {
    const { root } = fixture(t);
    const first = begin(root, { milestone: 'tooling', goal: 'Check', files: ['sample.txt'] });
    const path = join(root, '.invariant-agents', first.digest + '.json');
    if (damage === 'missing') rmSync(path);
    else {
      const checkpoint = JSON.parse(readFileSync(path, 'utf8'));
      checkpoint.files['sample.txt'] = Buffer.from('altered bytes').toString('base64');
      writeFileSync(path, JSON.stringify(checkpoint));
    }
    const result = current(root);
    assert.equal(result.status, 'stopped');
    assert.equal(result.reason, 'checkpoint-or-check-error');
    assert.equal(result.task, undefined);
    assert.equal(result.used, first.used);
  });
}

test('a late provider failure leaves the replacement run and assignment intact', async t => {
  const { root, start } = fixture(t);
  let replacement;
  await assert.rejects(start(() => {
    cancel(root);
    replacement = begin(root, { milestone: 'tooling', goal: 'Replacement', files: ['sample.txt'] });
    throw Error('late provider failure');
  }), /Run replaced/);
  const active = current(root);
  assert.equal(active.runId, replacement.runId);
  assert.equal(active.status, 'running');
  assert.equal(active.task.id, replacement.task.id);
  assert.equal(active.used, 1);
});

test('same reviewer cannot supply both verdicts', async t => {
  const { start } = fixture(t);
  const result = await start(task => task.role.endsWith('-reviewer') ? { actor: 'review' } : {});
  assert.equal(result.reason, 'reviewer-reused');
});

test('review corrections use the same hard cap and rerun real checks', async t => {
  const { start } = fixture(t);
  const result = await start(task => task.role === 'code-reviewer' ? { status: 'changes' } : {});
  assert.equal(result.reason, 'correction-limit');
  assert.equal(result.cycles, 3);
  assert.equal(result.events.filter(e => e.checks?.status === 'pass').length, 4);
});
