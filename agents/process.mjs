import { spawn, spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

let launcher;
function windowsJob() {
  if (launcher) return launcher;
  const dir = mkdtempSync(join(tmpdir(), 'invariant-job-'));
  process.once('exit', () => rmSync(dir, { recursive: true, maxRetries: 3 }));
  const exe = join(dir, 'WindowsJob.exe');
  const compiler = join(process.env.SystemRoot, 'Microsoft.NET/Framework64/v4.0.30319/csc.exe');
  const r = spawnSync(compiler, ['/nologo', '/noconfig', '/reference:System.dll', '/out:' + exe,
    fileURLToPath(new URL('./WindowsJob.cs', import.meta.url))],
  { cwd: dir, env: environment(), windowsHide: true, timeout: 10000 });
  if (r.status !== 0) throw Error('job-compile-failed');
  launcher = exe;
  return exe;
}

export function environment() {
  const keys = ['SystemRoot', 'WINDIR', 'ComSpec', 'PATH', 'PATHEXT', 'HOME', 'USERPROFILE',
    'APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'TMPDIR', 'LANG', 'ProgramFiles',
    'ProgramFiles(x86)', 'ProgramData', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE'];
  return Object.fromEntries(keys.filter(k => process.env[k]).map(k => [k, process.env[k]]));
}

function terminate(child) {
  if (!child.pid || child.exitCode !== null || child.signalCode) return true;
  if (process.platform === 'win32') {
    return child.kill();
  }
  try { process.kill(-child.pid, 'SIGKILL'); return true; }
  catch { return false; }
}

// Only terminate processes we started in this invocation. Never trust a saved PID.
export function execute(exe, args, { cwd, input = '', deadline, stopped = () => false,
  env = environment(), limit = 1024 * 1024 }) {
  return new Promise((resolve, reject) => {
    const reason = () => stopped() ? 'cancelled' : Date.now() >= deadline ? 'deadline' : null;
    const early = reason();
    if (early) return reject(Error(early));
    if (process.platform === 'win32') {
      args = [String(process.pid), exe, ...args];
      exe = windowsJob();
      const expired = reason();
      if (expired) return reject(Error(expired));
    }
    const child = spawn(exe, args, { cwd, env, shell: false, windowsHide: true,
      detached: process.platform !== 'win32', stdio: 'pipe' });
    let failure, size = 0;
    const stdout = [], stderr = [];
    function abort(code) {
      if (failure) return;
      failure = code;
      if (!terminate(child)) failure = 'termination-unconfirmed';
    }
    const timer = setInterval(() => {
      try { const code = reason(); if (code) abort(code); }
      catch { abort('control-error'); }
    }, 100);
    for (const [stream, chunks] of [[child.stdout, stdout], [child.stderr, stderr]]) {
      stream.on('data', chunk => {
        size += chunk.length;
        if (size > limit) abort('output-limit');
        else chunks.push(chunk);
      });
    }
    child.stdin.on('error', e => { if (e.code !== 'EPIPE') abort('input-error'); });
    child.on('error', () => { failure = 'launch-failed'; });
    child.on('close', code => {
      clearInterval(timer);
      if (failure) return reject(Error(failure));
      if (process.platform === 'win32' && code === 125) return reject(Error('job-launch-failed'));
      resolve({ code, stdout: Buffer.concat(stdout).toString(), stderr: Buffer.concat(stderr).toString() });
    });
    child.stdin.end(input);
  });
}
