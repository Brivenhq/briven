import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { join } from 'node:path';

export function hasPassingTest(tap, tests) {
  // Node counts an empty module as a pass named after the file. TAP escapes
  // Windows path separators, so normalize them before counting these wrappers.
  const files = new Set(tests);
  let wrappers = 0;
  for (const [, name] of tap.matchAll(/^ok \d+ - (.+)$/gm)) {
    if (files.has(name.replaceAll('\\\\', '/').replaceAll('\\#', '#'))) wrappers++;
  }
  const passed = /^# pass (\d+)$/m.exec(tap);
  return passed && Number(passed[1]) > wrappers;
}

export function checkPlan(root, milestone) {
  const tooling = milestone === 'tooling';
  const commands = [];
  let tests;
  if (tooling) {
    tests = readdirSync(join(root, 'agents'), { withFileTypes: true })
      .filter(entry => entry.isFile() && entry.name.endsWith('.test.mjs'))
      .map(entry => 'agents/' + entry.name).sort();
    if (!tests.length) return { commands, tests };
    commands.push([process.execPath, '--test', '--test-reporter=tap', ...tests]);
  } else {
    commands.push(
      ['cargo', 'fmt', '--all', '--', '--check'],
      ['cargo', 'clippy', '--workspace', '--all-targets', '--', '-D', 'warnings'],
      ['cargo', 'test', '--workspace', '--locked']
    );
  }

  return { commands, tests };
}

export function checks(root, milestone, deadline) {
  const tooling = milestone === 'tooling';
  const { commands, tests } = checkPlan(root, milestone);
  const results = [];
  if (!commands.length) return { status: 'blocked', results };
  const env = { ...process.env, CARGO_NET_OFFLINE: 'true' };
  delete env.NODE_TEST_CONTEXT;
  delete env.NODE_OPTIONS;
  for (const [exe, ...args] of commands) {
    const remaining = deadline - Date.now();
    if (remaining <= 0) return { status: 'blocked', results };
    const result = spawnSync(exe, args, {
      cwd: root, env, encoding: 'utf8', windowsHide: true,
      timeout: Math.min(remaining, 120000), maxBuffer: 1024 * 1024,
      stdio: ['ignore', 'pipe', 'pipe']
    });
    results.push({ check: tooling ? 'node --test agents/*.test.mjs' : 'cargo ' + args.join(' '),
      exit: result.status, error: result.error?.code });
    if (result.error || result.status === null) return { status: 'blocked', results };
    if (result.status !== 0) return { status: 'changes', results };
    if (tooling && !hasPassingTest(result.stdout, tests)) {
      return { status: 'blocked', results };
    }
  }
  return { status: 'pass', results };
}
