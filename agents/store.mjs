import { existsSync, lstatSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';

function regular(path, directory = false) {
  const stat = lstatSync(path);
  if (!(directory ? stat.isDirectory() : stat.isFile() && stat.nlink === 1)) throw Error('Unsafe state path');
}

export function stateDir(root) {
  const dir = join(root, '.invariant-agents');
  if (!existsSync(dir)) mkdirSync(dir, { mode: 0o700 });
  regular(dir, true);
  return dir;
}

// OS-backed SQLite locks are released even after a process crash.
const owned = new Set();
export function acquire(root, name) {
  if (!['controller', 'transition'].includes(name)) throw Error('invalid-lock');
  const path = join(stateDir(root), name + '.sqlite');
  if (existsSync(path)) regular(path);
  const db = new DatabaseSync(path, { timeout: name === 'transition' ? 2000 : 0 });
  try { db.exec('BEGIN EXCLUSIVE'); }
  catch { db.close(); throw Error('already-running'); }
  if (name === 'controller') owned.add(dirKey(root));
  return () => {
    if (name === 'controller') owned.delete(dirKey(root));
    db.close();
  };
}

const dirKey = root => join(root, '.invariant-agents');
export function workflowStore(root, change) {
  if (owned.has(dirKey(root))) return withStore(root, change);
  const release = acquire(root, 'controller');
  try {
    return withStore(root, store => {
      if (store.read('session')?.status === 'running') throw Error('Recovery required');
      return change(store);
    });
  } finally { release(); }
}

export function withStore(root, change) {
  const dir = stateDir(root);
  const release = acquire(root, 'transition');
  try {
    function read(name) {
      const path = join(dir, name + '.json');
      if (!existsSync(path)) return null;
      regular(path);
      return JSON.parse(readFileSync(path, 'utf8'));
    }
    function save(name, data) {
      if (!/^(current|session|[a-f0-9-]{36}|[a-f0-9]{64})$/.test(name)) throw Error('Unsafe state name');
      const temp = join(dir, randomUUID() + '.tmp');
      writeFileSync(temp, JSON.stringify(data, null, 2), { flag: 'wx', mode: 0o600, flush: true });
      renameSync(temp, join(dir, name + '.json'));
    }
    return change({ read, save });
  } finally {
    release();
  }
}
