import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { capture } from './checkpoint.mjs';
import { checkPlan, hasPassingTest } from './checks.mjs';
import { environment, execute } from './process.mjs';
import { codexBinary } from './providers/standalone.mjs';

export function git(root, ...args) {
  const r = spawnSync('git', ['--no-lazy-fetch', '--no-optional-locks', ...args],
    { cwd: root, env: environment(), windowsHide: true, encoding: 'utf8', timeout: 15000 });
  if (r.status !== 0 || r.error) throw Error('git-failed');
  return r.stdout;
}
export function clean(root) {
  return !git(root, 'status', '--porcelain=v1', '-z', '--untracked-files=all');
}

export function commit(root, job, state, guard) {
  const candidate = capture(root, job.files);
  if (state.status !== 'awaiting-founder' || state.reason !== 'checks-and-reviews-passed' ||
      candidate.digest !== state.digest) throw Error('unverified');
  const changed = git(root, 'status', '--porcelain=v1', '-z', '--no-renames', '--untracked-files=all')
    .split('\0').filter(Boolean).map(entry => entry.slice(3));
  if (!changed.length || changed.some(file => !job.files.includes(file))) throw Error('no-scoped-change');
  guard();
  git(root, 'add', '--', ...changed);
  const staged = git(root, 'diff', '--cached', '--name-only', '-z').split('\0').filter(Boolean);
  if (staged.sort().join() !== changed.sort().join() || git(root, 'diff', '--name-only') ||
      git(root, 'rev-parse', 'HEAD').trim() !== state.head) throw Error('index-drift');
  // A Git clean filter can change staged bytes even when git diff reports no drift.
  for (const path of staged) {
    const bytes = candidate.files[path];
    if (bytes === null) throw Error('index-drift');
    const reviewed = Buffer.from(bytes, 'base64').toString('utf8');
    const blob = git(root, 'cat-file', 'blob', ':' + path);
    if (blob !== reviewed && blob !== reviewed.replaceAll('\r\n', '\n')) throw Error('index-drift');
  }
  guard();
  git(root, 'commit', '-m', 'Invariant ' + job.milestone + ' / ' + job.id + ' / ' + state.runId);
  if (!clean(root)) throw Error('post-commit-drift');
  return git(root, 'rev-parse', 'HEAD').trim();
}

// Cargo build scripts and test binaries must never run in the controller's worktree.
function copyCandidate(root, dir, files) {
  const tracked = git(root, 'ls-files', '-z', '--', 'crates', 'examples', 'Cargo.toml',
    'Cargo.lock', 'rust-toolchain.toml').split('\0').filter(Boolean);
  const cp = capture(root, [...new Set([...files, ...tracked])]);
  for (const [name, bytes] of Object.entries(cp.files)) {
    if (bytes === null) continue;
    const target = join(dir, name);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, Buffer.from(bytes, 'base64'), { flag: 'wx' });
  }
}

// Structured, non-prose evidence so an agent can locate a failure without seeing tool output:
// compiler codes, lint names, in-scope file locations and failing test names. Messages,
// source lines and string literals are never included.
export function diagnostics(text, files) {
  const scope = new Set(files);
  const out = new Set();
  const add = value => { if (out.size < 24) out.add(value); };
  for (const m of text.matchAll(/\berror\[(E\d{4})\]/g)) add(m[1]);
  for (const m of text.matchAll(/`-D ([a-z0-9_:-]{1,80})` implied by|#\[(?:deny|warn|allow)\(([a-z0-9_:]{1,80})\)\]|rust-clippy\/[a-z]+\/index\.html#([a-z0-9_]{1,80})/g)) {
    add('lint:' + (m[1] ?? m[2] ?? ('clippy::' + m[3])).replaceAll('-', '_'));
  }
  for (const m of text.matchAll(/(?:-->|panicked at) ([A-Za-z0-9_./\\-]{1,200}):(\d{1,6}):(\d{1,6})/g)) {
    const path = m[1].replaceAll('\\', '/').replace(/^\.\//, '');
    if (scope.has(path)) add('at:' + path + ':' + m[2] + ':' + m[3]);
  }
  for (const m of text.matchAll(/^test ([A-Za-z0-9_:]{1,200}) \.\.\. FAILED$/gm)) add('test-failed:' + m[1]);
  return [...out];
}

export async function verify(root, job, controls) {
  const results = [];
  const { commands, tests } = checkPlan(root, job.milestone);
  if (!commands.length) return { status: 'blocked', results };
  const cwd = tests ? root : mkdtempSync(join(tmpdir(), 'invariant-checks-'));
  try {
    if (!tests) copyCandidate(root, cwd, job.files);
    for (const [exe, ...args] of commands) {
      // CreateProcessAsUserW does not resolve the rustup proxy through PATH.
      const windowsCargo = !tests && process.platform === 'win32';
      const cargo = windowsCargo ? join(process.env.USERPROFILE, '.cargo', 'bin', 'cargo.exe') : exe;
      const command = tests ? [exe, args] : [codexBinary(), ['sandbox', '-c',
        'sandbox_mode="workspace-write"', '-c', 'sandbox_workspace_write.network_access=false',
        '-c', 'sandbox_workspace_write.exclude_tmpdir_env_var=true',
        '-c', 'sandbox_workspace_write.exclude_slash_tmp=true', '--', cargo, ...args]];
      const r = await execute(...command, { ...controls, cwd,
        env: { ...environment(), CARGO_NET_OFFLINE: 'true',
          ...(windowsCargo ? { TMP: cwd, TEMP: cwd, TMPDIR: cwd } : {}) },
        deadline: Math.min(controls.deadline, Date.now() + 120000) });
      results.push({ check: tests ? 'node --test agents/*.test.mjs' : 'cargo ' + args.join(' '), exit: r.code });
      if (r.code !== 0) {
        if (r.code === null || /sandbox failed|not found|permission denied/i.test(r.stderr)) {
          return { status: 'blocked', results };
        }
        // Keep identifiers only. Never include raw stdout, stderr or source lines.
        results.at(-1).errors = diagnostics(r.stderr + '\n' + r.stdout, job.files);
        return { status: 'changes', results };
      }
      if (tests && !hasPassingTest(r.stdout, tests)) return { status: 'blocked', results };
    }
    return { status: 'pass', results };
  } finally {
    if (!tests) rmSync(cwd, { recursive: true, maxRetries: 2 });
  }
}
