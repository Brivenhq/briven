import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { fixture, mock } from './fixture.mjs';
import { authorize, validateReport } from './policy.mjs';
import { status, runSession, requestStop } from './session.mjs';
import { clean, git } from './verification.mjs';
import { decode } from './providers/standalone.mjs';
import { environment, execute } from './process.mjs';

function setup(t) {
  const f = fixture();
  t.after(f.cleanup);
  return f;
}

test('approval is explicit, ordered, capped and unable to change policy', t => {
  const { root, config } = setup(t);
  const roadmap = readFileSync(join(root, 'docs/ROADMAP.md'), 'utf8');
  const job = config.approvals[0];
  const check = (...approvals) => authorize({ ...config, approvals }, roadmap);
  check();
  check({ ...job, milestone: 'M0' }, { ...job, id: 'second', milestone: 'M1' });
  for (const milestone of ['M4', 'M99', 'all']) assert.throws(() => check({ ...job, milestone }));
  assert.throws(() => check({ ...job, milestone: 'M0' }, { ...job, id: 'next', milestone: 'M2' }));
  for (const file of ['.git/config', 'AGENTS.md', 'agents/checks.mjs', 'agents/autonomous.json',
    'docs/ROADMAP.md', 'docs/SPEC.md', 'package.json', '.codex/config.toml', 'crates/a/src/../x.rs']) {
    assert.throws(() => check({ ...job, milestone: 'M1', files: [file] }));
  }
  assert.throws(() => check({ ...job, approved: false }));
  assert.throws(() => check(job, job));
  for (const override of [{ minutes: 481 }, { maxAssignments: 0 }, { command: 'arbitrary' },
    { maxTokens: -1 }, { roles: { ...config.roles, 'testing-engineer': 'shell' } }]) {
    assert.throws(() => authorize({ ...config, ...override }, roadmap));
  }
});

test('isolated reviewer receives no verdicts, cannot edit or supply a fake actor', () => {
  const request = { id: 'id', writable: [], kind: 'review' };
  const report = { id: 'id', status: 'pass', summary: 'ok', findings: [], edits: [] };
  validateReport(request, report);
  for (const override of [{ edits: [{ path: 'README.md', content: 'edit' }] }, { id: 'old' },
    { status: 'changes' }, { actor: 'author' }, { summary: 'token=synthetic' }, { permissions: 'write' }]) {
    assert.throws(() => validateReport(request, { ...report, ...override }));
  }
});

test('Codex JSONL, Claude JSON and exhausted usage fail closed without raw errors', () => {
  const report = { id: 'abc' };
  const usage = { input_tokens: 12, output_tokens: 4 };
  const stdout = [{ type: 'item.completed', item: { type: 'agent_message', text: JSON.stringify(report) } },
    { type: 'turn.completed', usage }].map(e => JSON.stringify(e)).join('\n');
  assert.deepEqual(decode('codex', { code: 0, stdout }), { report, tokens: 16 });
  assert.deepEqual(decode('claude', { code: 0, stdout: JSON.stringify({ usage, structured_output: report }) }),
    { report, tokens: 16 });
  assert.throws(() => decode('codex', { code: 0, stdout: '{}' }), /provider-format/);
  assert.throws(() => decode('codex', { code: 1, stderr: '429 usage limit. Private diagnostics' }), /^Error: provider-limit$/);
  assert.throws(() => decode('claude', { code: 0, stdout: '{"is_error":true,"result":"quota"}' }), /provider-limit/);
});

test('multiple approved tasks advance, rerun reviews, commit locally and never replay completed IDs', async t => {
  const { root, config } = setup(t);
  config.maxAssignments = 20;
  config.approvals.push({ ...config.approvals[0], goal: 'Second update', id: 'second' });
  const handoffs = [];
  const providers = mock((task, report, name) => {
    handoffs.push([name, task.role]);
    if (task.kind === 'review') {
      assert.equal(name, 'claude');
      assert.deepEqual(task.reports, []);
      assert.equal(task.context.length, 1);
      assert.equal(task.context[0].checks.status, 'pass');
      assert.deepEqual(task.writable, []);
      if (task.role === 'security-reviewer' && !task.cycle) {
        report.status = 'changes';
        report.findings = ['Clarify synthetic guide'];
      }
    } else if (task.kind === 'correction') {
      assert.equal(name, 'codex');
      assert.deepEqual(task.reports.at(-1).findings, ['Clarify synthetic guide']);
    }
  });
  const result = await runSession(root, config, providers);
  assert.equal(result.status, 'awaiting-founder');
  assert.equal(result.tokens, 180);
  assert.equal(handoffs.length, 18);
  assert.equal(result.jobs.length, 2);
  assert.ok(result.jobs.every(j => j.cycles === 1 && j.commit.length === 40));
  assert.equal(git(root, 'rev-list', '--count', 'HEAD').trim(), '3');
  assert.ok(clean(root));
  assert.deepEqual(status(root).completed, ['synthetic-guide', 'second']);
  assert.ok(existsSync(join(root, '.invariant-agents', result.id + '.json')));
  assert.equal((await runSession(root, config, providers)).status, 'idle');
  assert.equal(handoffs.length, 18);
});

for (const [code, change, override] of [
  ['provider-limit', () => { throw Error('provider-limit'); }],
  ['assignment-limit', () => {}, { maxAssignments: 1 }],
  ['token-limit', () => {}, { maxTokens: 9 }],
  ['unauthorized-edit', (_, report) => report.edits.push({ path: 'AGENTS.md', content: 'bad' })],
  ['read-only', (task, report) => {
    if (task.kind === 'review') report.edits.push({ path: 'README.md', content: 'bad' });
  }],
  ['agent-blocked', (_, report) => { report.status = 'blocked'; }]
]) {
  test(code + ' stops the session without a commit', async t => {
    const { root, config } = setup(t);
    const s = await runSession(root, { ...config, ...override }, mock(change));
    assert.equal(s.status, 'stopped');
    assert.equal(s.reason, code);
    assert.equal(git(root, 'rev-list', '--count', 'HEAD').trim(), '1');
    assert.equal(readFileSync(join(root, 'AGENTS.md'), 'utf8'), 'Synthetic fixture only.');
    const retry = await runSession(root, config, mock());
    assert.equal(retry.reason, 'approval-halted');
    assert.equal(retry.assignments, 0);
  });
}

test('two tooling jobs fit a constrained budget with a repair and both independent reviews', async t => {
  const { root, config } = setup(t);
  config.maxAssignments = 12;
  config.approvals.push({ ...config.approvals[0], id: 'next', goal: 'Follow-up' });
  const result = await runSession(root, config, mock((task, report) => {
    if (task.role === 'code-reviewer' && !task.cycle && task.goal !== 'Follow-up') {
      report.status = 'changes';
      report.findings = ['Clarify the guide'];
    }
  }));
  assert.equal(result.status, 'awaiting-founder');
  assert.deepEqual(result.completed, ['synthetic-guide', 'next']);
  assert.equal(result.jobs[0].cycles, 1);
  assert.equal(result.assignments, 10);
  for (const job of result.jobs) {
    assert.deepEqual(job.reports.slice(-2).map(r => r.role), ['code-reviewer', 'security-reviewer']);
    assert.ok(job.commit);
  }
});

test('concurrent session excluded and emergency stop from a separate CLI interrupts dispatch', async t => {
  const { root, config } = setup(t);
  const cli = fileURLToPath(new URL('./autonomous.mjs', import.meta.url));
  const s = await runSession(root, config, mock(async () => {
    await assert.rejects(runSession(root, config, mock()), /already-running/);
    const output = execFileSync(process.execPath, [cli, 'stop'], { cwd: root, env: environment(), encoding: 'utf8' });
    assert.equal(JSON.parse(output).status, 'stop-requested');
  }));
  assert.equal(s.reason, 'cancelled');
  assert.equal(s.assignments, 1);
  assert.ok(clean(root));
  assert.equal(requestStop(root), 'idle');
});

for (const phase of ['ready', 'dispatch']) {
  test('process crash during ' + phase + ' releases lock and preserves reservations', async t => {
    const { root, config } = setup(t);
    const source = [
      'import { runSession } from "' + new URL('./session.mjs', import.meta.url).href + '";',
      'import { mock } from "' + new URL('./fixture.mjs', import.meta.url).href + '";',
      'await runSession(process.cwd(), ' + JSON.stringify(config) + ', mock(() => {',
      phase === 'dispatch' ? 'process.exit(71);' : '',
      '}), s => { if(s.assignments === 1) process.exit(72); });'
    ].join('\n');
    const r = spawnSync(process.execPath, ['--input-type=module', '-e', source],
      { cwd: root, env: environment(), encoding: 'utf8' });
    assert.equal(r.status, phase === 'dispatch' ? 71 : 72, r.stderr);
    const before = status(root);
    assert.equal(before.status, 'running');
    assert.equal(before.assignments, 1);
    const after = await runSession(root, config, mock());
    assert.equal(after.id, before.id);
    if (phase === 'dispatch') {
      assert.equal(after.reason, 'reconciliation-required');
      assert.equal(after.assignments, 1);
    } else {
      assert.equal(after.status, 'awaiting-founder');
      assert.equal(after.assignments, 6);
      assert.equal(after.deadline, before.deadline);
    }
  });
}

test('deadline terminates child and its descendant before delayed write', async t => {
  const { root } = setup(t);
  const roundtrip = await execute(process.execPath, ['-e', 'process.stdin.pipe(process.stdout)'],
    { cwd: root, input: 'synthetic', deadline: Date.now() + 15000 });
  assert.equal(roundtrip.stdout, 'synthetic');
  const marker = join(root, 'descendant.txt');
  const child = "require('node:fs').writeFileSync('started.txt','yes');setTimeout(() => require('node:fs').writeFileSync('descendant.txt','late'),1200)";
  writeFileSync(join(root, 'child.cjs'), child);
  const source = "require('node:child_process').spawn(process.execPath,['child.cjs'],{windowsHide:true});setInterval(()=>{},1000)";
  await assert.rejects(execute(process.execPath, ['-e', source], { cwd: root, deadline: Date.now() + 550 }), /deadline/);
  assert.equal(readFileSync(join(root, 'started.txt'), 'utf8'), 'yes');
  await new Promise(resolve => setTimeout(resolve, 1200));
  assert.equal(existsSync(marker), false);
});

test('a stopped process and oversized output never return a successful result', async t => {
  const { root } = setup(t);
  const options = { cwd: root, deadline: Date.now() + 15000 };
  await assert.rejects(execute(process.execPath, ['-e', 'console.log("xxxx")'],
    { ...options, limit: 2 }), /output-limit/);
  await assert.rejects(execute(process.execPath, ['-e', 'setInterval(()=>{},500)'],
    { ...options, stopped: () => true }), /cancelled/);
});

test('out-of-band changes during review invalidate the digest and prevent a commit', async t => {
  const { root, config, write } = setup(t);
  const run = await runSession(root, config, mock(task => {
    if (task.kind === 'review') write('README.md', 'verified but changed');
  }));
  assert.equal(run.reason, 'drift');
  assert.equal(git(root, 'rev-list', '--count', 'HEAD').trim(), '1');
});

test('unexpected staged transformation cannot enter a verified commit', async t => {
  const { root, config, write } = setup(t);
  // Built-in Git ident conversion alters the staged blob without running a filter program.
  write('.gitattributes', 'README.md ident\n');
  git(root, 'add', '.gitattributes');
  git(root, 'commit', '-qm', 'Synthetic attributes');
  const before = git(root, 'rev-parse', 'HEAD');
  const s = await runSession(root, config, mock((task, report) => {
    if (task.role === 'documentation-engineer') report.edits[0].content = 'verified $Id: synthetic $\n';
  }));
  assert.equal(s.reason, 'index-drift');
  assert.equal(git(root, 'rev-parse', 'HEAD'), before);
});

test('claude subscription limit wording is classified as provider-limit', () => {
  assert.throws(() => decode('claude', { code: 0,
    stdout: '{"is_error":true,"result":"You\'ve hit your session limit · resets 3am"}' }), /provider-limit/);
  assert.throws(() => decode('claude', { code: 1, stdout: 'Claude AI usage limit reached|1797400000' }),
    /^Error: provider-limit$/);
});

test('controller applies rustfmt to authored Rust files before the snapshot', async t => {
  const { formatRust, rustfmtBinary } = await import('./session.mjs');
  const { mkdtempSync, writeFileSync: write, readFileSync: read, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const probe = spawnSync(rustfmtBinary(), ['--version'], { env: environment(), windowsHide: true });
  if (probe.status !== 0) return t.skip('rustfmt unavailable');
  const dir = mkdtempSync(join(tmpdir(), 'invariant-fmt-'));
  t.after(() => rmSync(dir, { recursive: true, maxRetries: 3 }));
  write(join(dir, 'a.rs'), 'fn  main( ){let x=1;println!("{}",x);}\n');
  write(join(dir, 'b.rs'), 'fn broken( {\n');
  write(join(dir, 'c.md'), 'fn  untouched( ){}\n');
  await formatRust(dir, ['a.rs'], { deadline: Date.now() + 60000 });
  assert.equal(read(join(dir, 'a.rs'), 'utf8').replaceAll('\r\n', '\n'),
    'fn main() {\n    let x = 1;\n    println!("{}", x);\n}\n');
  await formatRust(dir, ['b.rs', 'c.md'], { deadline: Date.now() + 60000 });
  assert.equal(read(join(dir, 'b.rs'), 'utf8'), 'fn broken( {\n');
  assert.equal(read(join(dir, 'c.md'), 'utf8'), 'fn  untouched( ){}\n');
  await assert.rejects(formatRust(dir, ['a.rs'], { deadline: Date.now() + 60000, stopped: () => true }), /cancelled/);
});

test('failed checks expose only codes, lint names, in-scope locations and test names', async () => {
  const { diagnostics } = await import('./verification.mjs');
  const output = [
    'error: unneeded `return` statement',
    '  --> crates\\contract\\src\\lib.rs:12:5',
    '12 |     return "secret token: abc";',
    '   = help: for further information visit https://rust-lang.github.io/rust-clippy/master/index.html#needless_return',
    'error[E0425]: cannot find value `x`',
    ' --> C:/Users/someone/outside.rs:1:1',
    '   = note: `-D unused-imports` implied by `-D warnings`',
    'test validation::rejects_bom ... FAILED',
    "thread 'x' panicked at crates/contract/tests/contract.rs:88:5:"].join('\n');
  const found = diagnostics(output, ['crates/contract/src/lib.rs', 'crates/contract/tests/contract.rs']);
  assert.deepEqual([...found].sort(), ['E0425', 'at:crates/contract/src/lib.rs:12:5',
    'at:crates/contract/tests/contract.rs:88:5', 'lint:clippy::needless_return', 'lint:unused_imports',
    'test-failed:validation::rejects_bom'].sort());
  assert.doesNotMatch(JSON.stringify(found), /secret|outside|cannot find/);
});
