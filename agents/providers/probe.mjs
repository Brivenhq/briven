import { randomUUID } from 'node:crypto';
import { adapter } from './standalone.mjs';

export async function probe(stopped, name = 'codex') {
  const id = randomUUID();
  const { report, tokens } = await adapter(name).delegate({
    id, role: 'code-reviewer', kind: 'review', writable: [],
    goal: 'Synthetic connectivity check only. For this valid fixture return status pass, summary equal to the sum of the two numbers in decimal digits only, empty edits and findings.',
    fixture: [17, 24]
  }, { deadline: Date.now() + 60000, stopped });
  if (report.id !== id || report.status !== 'pass' || report.summary !== '41' ||
      report.findings.length || report.edits.length || !tokens) throw Error('probe-failed');
  return { provider: name, verified: true, tokens };
}
