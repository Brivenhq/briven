import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  linkSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, unlinkSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { capture } from './checkpoint.mjs';

function fixture(t) {
  const base = resolve(tmpdir());
  const root = mkdtempSync(join(base, 'invariant checkpoint '));
  t.after(() => {
    assert.equal(dirname(root), base);
    assert.ok(basename(root).startsWith('invariant checkpoint '));
    rmSync(root, { recursive: true, maxRetries: 3 });
  });
  const git = (...args) => execFileSync('git', args, {
    cwd: root, encoding: 'utf8', windowsHide: true,
    env: { ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^GIT_/i.test(key))),
      GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
      GIT_CONFIG_NOSYSTEM: '1' },
  });
  git('init', '-q');
  writeFileSync(join(root, '.gitignore'), '.invariant-agents/\nignored.txt\n');
  writeFileSync(join(root, 'tracked.txt'), 'initial');
  git('add', '.gitignore', 'tracked.txt');
  git('-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid',
    'commit', '-q', '-m', 'Fixture');
  return { root, git };
}

test('Git checkpoint captures exact scoped dirty, new and deleted bytes without staging', t => {
  const { root, git } = fixture(t);
  const names = ['tracked.txt', 'new.bin'];
  const first = capture(root, names);
  assert.equal(first.head, git('rev-parse', 'HEAD').trim());
  assert.equal(first.files['new.bin'], null);
  writeFileSync(join(root, 'tracked.txt'), 'changed\r\n');
  writeFileSync(join(root, 'new.bin'), Buffer.from([0, 255]));
  const status = git('status', '--porcelain');
  const second = capture(root, names);
  assert.notEqual(first.digest, second.digest);
  assert.equal(Buffer.from(second.files['tracked.txt'], 'base64').toString(), 'changed\r\n');
  assert.equal(second.files['new.bin'], 'AP8=');
  assert.deepEqual(capture(root, [...names].reverse()), second);
  assert.equal(git('status', '--porcelain'), status);
  unlinkSync(join(root, 'tracked.txt'));
  const third = capture(root, names);
  assert.equal(third.files['tracked.txt'], null);
  assert.notEqual(third.digest, second.digest);
});

test('unscoped, staged, ignored and oversized files block a checkpoint', t => {
  const { root, git } = fixture(t);
  assert.throws(() => capture(root, ['ignored.txt']), /Ignored/);
  writeFileSync(join(root, 'new.txt'), Buffer.alloc(2 * 1024 * 1024 + 1));
  assert.throws(() => capture(root, ['new.txt']), /2 MiB/);
  assert.throws(() => capture(root, ['tracked.txt']), /outside/);
  writeFileSync(join(root, 'new.txt'), 'fixture');
  git('add', 'new.txt');
  assert.throws(() => capture(root, ['new.txt']), /Staged/);
});

test('rejects unsafe names and ambiguous scope before inspecting any repository', () => {
  for (const names of [[], ['a', 'A'], ['x/../file'], ['a\\b'], ['//host/share'],
    ['c:/file'], ['.GiT/config'], ['.invariant-agents/data'], ['config/.env.local'],
    ['.ssh/id_rsa'], ['credentials.json'], ['private.pem'], ['AUX.txt'], ['a:stream'],
    ['a.'], Array(129).fill('a')]) {
    assert.throws(() => capture(null, names), /checkpoint/);
  }
});

test('does not snapshot hard links or walk directory junctions', t => {
  const { root } = fixture(t);
  linkSync(join(root, 'tracked.txt'), join(root, 'alias.txt'));
  assert.throws(() => capture(root, ['alias.txt']), /regular files/);
  mkdirSync(join(root, 'folder'));
  symlinkSync(join(root, 'folder'), join(root, 'link'), 'junction');
  assert.throws(() => capture(root, ['link/file']), /regular files/);
});
