import { start, reply, current, cancel } from './workflow.mjs';

const root = process.cwd();
const [command, ...args] = process.argv.slice(2);
function execute() {
  if (command === 'start' && args.length >= 3) {
    const [milestone, goal, ...files] = args;
    return start(root, { milestone, goal, files });
  }
  if (command === 'reply' && args.length === 4) {
    const [id, actor, status, summary] = args;
    return reply(root, { id, actor, status, summary });
  }
  if (command === 'status' && !args.length) return current(root);
  if (command === 'stop' && !args.length) return cancel(root);
  throw Error('Usage');
}

try {
  const state = execute();
  console.log(JSON.stringify(state, null, 2));
  if (state.status === 'stopped') process.exitCode = 1;
} catch (error) {
  const known = /^(Usage|Expected |Invalid |Unsafe |Ignored |Git |Checkpoint |Changes |Staged,|Run already active|No run|File changed)/;
  console.error(known.test(error.message) ? error.message : 'State, lock or repository error');
  console.error('See agents/README.md for command syntax and recovery.');
  process.exitCode = 2;
}
