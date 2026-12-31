import { fail, serve } from '#service';
import { parseGraph } from './graph.mjs';
import * as p from './projects.mjs';

const COMMANDS = {
  create: p.create, delete: p.remove, readme: p.saveReadme, agent: p.saveAgent, 'agent-delete': p.deleteAgent,
  dag: p.saveDag, 'dag-add': p.addDag, 'dag-remove': p.removeDag, 'dag-default': p.defaultDag,
};
serve({
  'GET api/status': () => p.list(),
  'POST api/project': ({ body }) => p.detail(body.name),
  'POST api/check': ({ body }) => parseGraph(typeof body.text === 'string' ? body.text : ''),
  'POST api/command': ({ body }) => {
    const run = Object.hasOwn(COMMANDS, body.command) ? COMMANDS[body.command] : fail('没有这个操作');
    return run(body.args && typeof body.args === 'object' ? body.args : {});
  },
}, { limit: 600_000 });
