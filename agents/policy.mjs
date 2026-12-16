import { mkdirSync, readFileSync, writeFileSync, renameSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { roles } from './workflow.mjs';
import { validateScope } from './checkpoint.mjs';

const line = text => typeof text === 'string' && text.trim() && text.length <= 1200 &&
  !/[\x00-\x1f\x7f]|bearer\s|sk-[a-z0-9_-]{12}|-----BEGIN .*PRIVATE|(?:password|api[_-]?key|token)\s*[:=]/i.test(text);
const inRange = (value, max) => Number.isInteger(value) && value > 0 && value <= max;
const exact = (obj, keys) => obj && Object.keys(obj).sort().join(' ') === keys.split(' ').sort().join(' ');
const requireThat = (ok, code) => { if (!ok) throw Error(code); };

function owner(path, milestone) {
  if (path.split('/').some(p => p.startsWith('.') || /^(agents|claude)\.md$/i.test(p))) return;
  if (/^(README\.md|docs\/(?:guides|decisions)\/[\w/-]+\.md)$/.test(path)) return 'documentation-engineer';
  if (milestone === 'tooling') return;
  if (/^(?:Cargo\.(toml|lock)|rust-toolchain\.toml|crates\/[\w-]+\/(?:Cargo\.toml|src\/[\w/-]+\.rs))$/.test(path)) {
    return 'software-engineer';
  }
  if (/^(?:crates\/[\w-]+\/tests\/[\w/-]+\.rs|examples\/[\w/.-]+\.json)$/.test(path)) return 'testing-engineer';
}

export function authorize(config, roadmap) {
  requireThat(exact(config, 'minutes maxAssignments maxTokens providerSeconds roles approvals') &&
    inRange(config.minutes, 480) && inRange(config.maxAssignments, 200) &&
    inRange(config.maxTokens, 10000000) && inRange(config.providerSeconds, 1800) &&
    exact(config.roles, roles.join(' ')) && roles.every(role => ['codex', 'claude'].includes(config.roles[role])) &&
    Array.isArray(config.approvals) && config.approvals.length <= 16, 'invalid-config');
  const ids = new Set();
  const order = [...roadmap.matchAll(/^## (M[0-3]) /gm)].map(m => m[1]);
  let last;
  for (const job of config.approvals) {
    requireThat(exact(job, 'id approved milestone goal files') && job.approved === true &&
      typeof job.id === 'string' && /^[a-z][a-z0-9-]{2,63}$/.test(job.id) &&
      !ids.has(job.id) && line(job.goal), 'invalid-approval');
    ids.add(job.id);
    if (job.milestone !== 'tooling') {
      requireThat(order.join() === 'M0,M1,M2,M3' && order.includes(job.milestone) &&
        (!last || order.indexOf(job.milestone) === order.indexOf(last) + 1), 'roadmap-boundary');
    }
    requireThat(!last || (job.milestone === 'tooling') === (last === 'tooling'), 'roadmap-boundary');
    last = job.milestone;
    validateScope(job.files);
    requireThat(job.files.every(path => owner(path, job.milestone)), 'protected-path');
  }
}

export function packet(root, task, cp, baseline, reports) {
  const review = task.role.endsWith('-reviewer');
  const correction = task.role === 'software-engineer' && task.cycle > 0;
  const writable = task.files.filter(path => correction || owner(path, task.milestone) === task.role);
  const contents = archive => Object.fromEntries(task.files.map(path =>
    [path, archive.files[path] === null ? null : Buffer.from(archive.files[path], 'base64').toString('utf8')]));
  const guidance = Object.fromEntries(['AGENTS.md', 'CLAUDE.md', 'docs/SPEC.md', 'docs/ROADMAP.md']
    .map(path => [path, readFileSync(join(root, path), 'utf8')]));
  const request = { ...task, kind: review ? 'review' : correction ? 'correction' : 'assignment',
    guidance, writable, source: contents(cp), original: contents(baseline),
    reports: review ? [] : reports,
    protocol: 'Controller verified Git and supplied guidance. No recursive orchestration. Do not run tools. Report pass with zero edits if your role has nothing to change. Do not claim checks you did not run.' };
  if (Buffer.byteLength(JSON.stringify(request)) > 512 * 1024) throw Error('context-limit');
  return request;
}

export function validateReport(request, report) {
  requireThat(exact(report, 'id status summary findings edits') && report.id === request.id &&
    ['pass', 'blocked', 'changes'].includes(report.status) && line(report.summary) &&
    Array.isArray(report.edits) && Array.isArray(report.findings) && report.findings.length <= 10 &&
    report.findings.every(line), 'invalid-report');
  if (report.status === 'changes') requireThat(request.kind === 'review' && report.findings.length, 'invalid-finding');
  if (report.edits.length) requireThat(report.status === 'pass' && request.kind !== 'review', 'read-only');
  const seen = new Set();
  for (const edit of report.edits) {
    requireThat(exact(edit, 'path content') && request.writable.includes(edit.path) &&
      !seen.has(edit.path) && typeof edit.content === 'string' &&
      !edit.content.includes('\0') && Buffer.byteLength(edit.content) <= 256 * 1024, 'unauthorized-edit');
    seen.add(edit.path);
  }
}

export function apply(root, edits) {
  for (const edit of edits) {
    const path = join(root, edit.path);
    mkdirSync(dirname(path), { recursive: true });
    const temp = join(dirname(path), randomUUID() + '.tmp');
    writeFileSync(temp, edit.content, { flag: 'wx', flush: true });
    renameSync(temp, path);
  }
}
