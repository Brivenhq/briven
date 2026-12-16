import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { execFileSync } from 'node:child_process';
import { environment } from './process.mjs';
import { roles } from './workflow.mjs';

export function fixture() {
  const root = mkdtempSync(join(tmpdir(), 'invariant-synthetic-'));
  const git = (...args) => execFileSync('git', args, { cwd: root, windowsHide: true,
    env: { ...environment(), GIT_CONFIG_NOSYSTEM: '1',
      GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null' } });
  const write = (path, content) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  };
  git('init', '-q');
  git('config', 'user.name', 'Synthetic Fixture');
  git('config', 'user.email', 'fixture@example.invalid');
  git('config', 'core.autocrlf', 'false');
  git('config', 'commit.gpgsign', 'false');
  write('.gitignore', '/.invariant-agents/\n');
  for (const name of ['AGENTS.md', 'CLAUDE.md', 'docs/SPEC.md']) write(name, 'Synthetic fixture only.');
  write('docs/ROADMAP.md', '## M0 Foundation\n## M1 Contract\n## M2 Runner\n## M3 Preview\n');
  write('README.md', 'before');
  write('agents/synthetic.test.mjs', [
    "import test from 'node:test';",
    "import assert from 'node:assert/strict';",
    "import { readFileSync } from 'node:fs';",
    "test('guide has content', () => assert.match(readFileSync('README.md','utf8'), /^verified/));"
  ].join('\n'));
  git('add', '.');
  git('commit', '-qm', 'Synthetic baseline');
  const config = { minutes: 2, maxAssignments: 15, maxTokens: 1000, providerSeconds: 10,
    roles: Object.fromEntries(roles.map(role => [role, role.endsWith('-reviewer') ? 'claude' : 'codex'])),
    approvals: [{ id: 'synthetic-guide', approved: true, milestone: 'tooling',
      goal: 'Update synthetic guide', files: ['README.md'] }] };
  return { root, config, write, cleanup: () => rmSync(root, { recursive: true, maxRetries: 3 }) };
}

export function mock(intercept = () => {}) {
  return name => ({ name, async delegate(task, controls) {
    const report = { id: task.id, status: 'pass', summary: 'Synthetic ' + task.role, findings: [], edits: [] };
    if (task.writable.includes('README.md')) {
      report.edits.push({ path: 'README.md', content: 'verified ' + task.goal + ' ' + task.cycle });
    }
    await intercept(task, report, name, controls);
    return { report, tokens: 10 };
  } });
}
