import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';

// Never put filenames in a shell command, or return raw Git diagnostics to a provider.
function git(root, args, input) {
  const result = spawnSync('git', [
    '--no-optional-locks', '--no-lazy-fetch', '-c', 'core.fsmonitor=false', ...args,
  ], {
    cwd: root, input, encoding: 'utf8', windowsHide: true, timeout: 10_000,
  });
  if (input && result.status === 1 && !result.error) return ''; // check-ignore found none
  if (result.error || result.status !== 0) throw new Error('Git checkpoint inspection failed');
  return result.stdout;
}

export function validateScope(files) {
  if (!Array.isArray(files) || !files.length || files.length > 128) {
    throw new Error('Expected 1 to 128 checkpoint paths');
  }
  const seen = new Set();
  for (const name of files) {
    if (typeof name !== 'string' || name.length > 240 || seen.has(name.toLowerCase())) {
      throw new Error('Invalid or duplicate checkpoint path');
    }
    for (const part of name.split('/')) {
      if (!/^[a-z0-9_.-]+$/i.test(part) || part.endsWith('.') ||
          /^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.|$)/i.test(part) ||
          /^(\.git|\.invariant-agents|\.ssh|\.aws|\.gnupg|\.npmrc|\.netrc|\.pypirc)$/i.test(part) ||
          /(^|[._-])(env|secrets?|credentials?|passwords?|tokens?|id_rsa|id_ed25519)([._-]|$)/i.test(part) ||
          /\.(key|pem|pfx|p12|jks|kdbx)$/i.test(part)) {
        throw new Error('Unsafe checkpoint path');
      }
    }
    seen.add(name.toLowerCase());
  }
}

function fileSize(root, name) {
  let path = root;
  const parts = name.split('/');
  for (const [index, part] of parts.entries()) {
    path = join(path, part);
    const stat = lstatSync(path, { throwIfNoEntry: false });
    if (!stat) return null;
    if (index === parts.length - 1 && stat.isFile() && stat.nlink === 1) return stat.size;
    if (!stat.isDirectory() || index === parts.length - 1) {
      throw new Error('Checkpoint requires regular files and unlinked directories');
    }
  }
}

function digestOf(head, files) {
  const entries = Object.keys(files).sort().map(name => [name, files[name]]);
  return createHash('sha256').update(JSON.stringify([head, entries])).digest('hex');
}

export function verifyCheckpoint(store, { head, digest, files }) {
  validateScope(files);
  if (typeof digest !== 'string' || !/^[a-f0-9]{64}$/.test(digest)) throw Error('Invalid digest');
  const cp = store.read(digest);
  if (cp?.digest !== digest || cp.head !== head || Object.keys(cp.files).length !== files.length ||
      !files.every(name => Object.hasOwn(cp.files, name)) || digestOf(head, cp.files) !== digest) {
    throw Error('Invalid checkpoint');
  }
}

// A read-only Git baseline plus exact working tree bytes, including untracked files.
// Keep this local. A caller may share the digest, never the payload.
export function capture(root, files) {
  validateScope(files);
  if (['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_COMMON_DIR'].some(key => key in process.env)) {
    throw new Error('Alternate Git directories are unsupported');
  }
  root = realpathSync(root);
  const names = [...files].sort();
  if (git(root, ['rev-parse', '--show-prefix']).trim()) throw new Error('Expected Git root');
  if (!git(root, ['check-ignore', '--stdin', '-z'], '.invariant-agents/current.json\0') ||
      git(root, ['ls-files', '-z', '--', '.invariant-agents/'])) {
    throw new Error('Expected ignored, untracked state directory');
  }
  const head = git(root, ['rev-parse', '--verify', 'HEAD']).trim();
  const sizes = names.map(name => fileSize(root, name));
  if (sizes.reduce((sum, size) => sum + (size ?? 0), 0) > 2 * 1024 * 1024) {
    throw new Error('Checkpoint exceeds 2 MiB');
  }
  if (git(root, ['check-ignore', '--no-index', '--stdin', '-z'], names.join('\0') + '\0')) {
    throw new Error('Ignored checkpoint path');
  }
  const status = git(root, ['status', '--porcelain=v1', '-z', '--untracked-files=all',
    '--no-renames', '--ignore-submodules=none']);
  for (const entry of status.split('\0').filter(Boolean)) {
    if (!['??', ' M', ' D'].includes(entry.slice(0, 2))) {
      throw new Error('Staged, conflicted or unsupported Git changes');
    }
    if (!names.includes(entry.slice(3))) throw new Error('Changes outside checkpoint scope');
  }
  const entries = names.map((name, index) => {
    if (sizes[index] === null) return [name, null];
    const bytes = readFileSync(join(root, name));
    if (bytes.length !== sizes[index]) throw new Error('File changed during checkpoint');
    return [name, bytes.toString('base64')];
  });
  const contents = Object.fromEntries(entries);
  return { head, digest: digestOf(head, contents), files: contents };
}
