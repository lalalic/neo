import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { app } from '../../_shared/test/harness.mjs';
import { parseGraph } from '../server/graph.mjs';

const who = { GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.invalid', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.invalid' };
const log = dir => execFileSync('git', ['-C', dir, 'log', '--format=%s'], { encoding: 'utf8' }).trim().split('\n');

test('reads Mermaid flowcharts the way the projects use them', () => {
  const g = parseGraph('flowchart TD\n    acquire[agent:acquirer] --> stt[agent:transcriber]\n    stt --> a & b\n    a[agent:x] -->|ok| c[agent:y]\n    b[agent:z] --> c\n    %% note\n    classDef k fill:#fff\n');
  assert.deepEqual(g.nodes.map(n => [n.id, n.agent, n.level]), [['acquire', 'acquirer', 0], ['stt', 'transcriber', 1], ['a', 'x', 2], ['b', 'z', 2], ['c', 'y', 3]]);
  assert.equal(g.edges.length, 5);
  assert.deepEqual(g.problems, []);
  assert.ok(parseGraph('flowchart LR\n a[agent:a] --> b[agent:b]\n b --> a\n').problems.some(p => p.level === 'error' && /环/.test(p.text)));
  assert.ok(parseGraph('a --> b').problems.some(p => p.level === 'error'));
  assert.ok(parseGraph('flowchart TD\n solo\n').problems.some(p => p.level === 'warn'));
});

test('collects, creates, edits and deletes projects', async () => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'neo-root-')));
  // An existing complete project with two named DAGs, and a Git folder that is not a project yet.
  const old = path.join(root, 'old');
  fs.mkdirSync(path.join(old, 'agents'), { recursive: true });
  for (const [f, t] of Object.entries({ 'README.md': '# Old one\n\nKeeps things.\n', 'AGENTS.md': 'dev\n', 'graph.mmd': 'flowchart TD\n  a[agent:a]\n',
    'graph-extra.mmd': 'flowchart TD\n  a[agent:a] --> b[agent:shared]\n', 'agents/a.agent.md': '---\nname: a\ndescription: first\ntype: worker\n---\n',
    'project.run.json': JSON.stringify({ schemaVersion: 1, graphs: { main: 'graph.mmd', extra: 'graph-extra.mmd' }, defaultDag: 'main' }, null, 2) + '\n' })) fs.writeFileSync(path.join(old, f), t);
  execFileSync('git', ['init', '-q', '-b', 'main', old]);
  fs.mkdirSync(path.join(root, 'half', '.git'), { recursive: true });
  fs.mkdirSync(path.join(root, 'plain'));

  const a = await app('projects', { env: { NEO_ROOT: root, ...who } });
  const send = (command, args) => a.post('api/command', { command, args });
  try {
    let s = (await a.get('api/status')).body;
    assert.equal(s.root, root);
    assert.deepEqual(s.projects.map(p => [p.name, p.title, p.detail, p.agents, p.dags]), [['old', 'Old one', 'Keeps things.', 1, ['main', 'extra']]]);
    assert.deepEqual(s.others.map(p => [p.name, p.missing]), [['half', ['README.md', 'AGENTS.md', 'graph.mmd']]]);

    // Create
    assert.equal((await send('create', { name: 'Bad Name' })).status, 422);
    assert.equal((await send('create', { name: 'old' })).status, 409);
    let r = await send('create', { name: 'zz-test', title: 'Test', description: 'Just a test', agent: 'scout' });
    assert.equal(r.status, 200, JSON.stringify(r.body));
    assert.equal(r.body.committed, true, r.body.why);
    const dir = path.join(root, 'zz-test');
    assert.ok(fs.existsSync(path.join(dir, '.git')));
    assert.deepEqual(log(dir), ['Create zz-test from the Neo projects page']);
    let p = r.body.project;
    assert.deepEqual([p.title, p.agents.map(x => x.name), p.dags[0].graph.nodes[0].agent, p.dags[0].graph.problems], ['Test', ['scout'], 'scout', []]);
    assert.equal((await a.get('api/status')).body.projects.length, 2);

    // README, guarded by version
    assert.equal((await send('readme', { project: 'zz-test', text: '# Changed\n' })).status, 409);
    r = await send('readme', { project: 'zz-test', text: '# Changed\n\nNew words.', version: p.readme.version });
    assert.equal(r.status, 200); assert.equal(r.body.project.title, 'Changed');
    assert.equal((await send('readme', { project: 'zz-test', text: '# Again\n', version: p.readme.version })).status, 409);
    p = r.body.project;

    // Agents
    assert.equal((await send('agent', { project: 'zz-test', name: 'writer', text: '---\nname: other\ndescription: x\n---\n' })).status, 422);
    r = await send('agent', { project: 'zz-test', name: 'writer', text: '---\nname: writer\ndescription: Writes\ntype: worker\n---\n\n# Writer\n' });
    assert.equal(r.status, 200);
    const writer = r.body.project.agents.find(x => x.name === 'writer');
    assert.equal(writer.description, 'Writes');
    r = await send('agent', { project: 'zz-test', name: 'writer', text: writer.text.replace('Writes', 'Writes more'), version: writer.version });
    assert.equal(r.body.project.agents.find(x => x.name === 'writer').description, 'Writes more');

    // DAGs: the main graph uses scout; a cycle is refused; a named DAG needs project.run.json
    const main = r.body.project.dags[0];
    assert.equal((await send('dag', { project: 'zz-test', file: 'graph.mmd', text: 'flowchart TD\n s[agent:scout] --> w[agent:writer]\n w --> s\n', version: main.version })).status, 422);
    r = await send('dag', { project: 'zz-test', file: 'graph.mmd', text: 'flowchart TD\n s[agent:scout] --> w[agent:writer]\n', version: main.version });
    assert.equal(r.status, 200);
    assert.deepEqual(r.body.project.dags[0].graph.edges, [['s', 'w']]);
    assert.equal((await send('agent-delete', { project: 'zz-test', name: 'writer' })).status, 422);
    assert.equal((await send('dag-add', { project: 'zz-test', name: 'second' })).status, 422);
    assert.equal((await send('dag', { project: 'zz-test', file: '../x.mmd', text: 'flowchart TD\n a\n' })).status, 404);

    // Named DAGs on a run-enabled project
    r = await send('dag-add', { project: 'old', name: 'third' });
    assert.equal(r.status, 200, JSON.stringify(r.body));
    assert.deepEqual(r.body.project.dags.map(d => [d.file, d.names, d.default]), [['graph.mmd', ['main'], true], ['graph-extra.mmd', ['extra'], false], ['graph-third.mmd', ['third'], false]]);
    assert.ok(r.body.project.dags[1].graph.problems.some(x => /shared/.test(x.text)));
    assert.equal((await send('dag-remove', { project: 'old', file: 'graph.mmd' })).status, 422);
    r = await send('dag-default', { project: 'old', name: 'extra' });
    assert.equal(r.body.project.run.defaultDag, 'extra');
    assert.equal((await send('dag-remove', { project: 'old', file: 'graph-extra.mmd' })).status, 422);
    r = await send('dag-remove', { project: 'old', file: 'graph-third.mmd' });
    assert.equal(r.status, 200);
    assert.ok(!fs.existsSync(path.join(old, 'graph-third.mmd')));
    assert.deepEqual(JSON.parse(fs.readFileSync(path.join(old, 'project.run.json'), 'utf8')).graphs, { main: 'graph.mmd', extra: 'graph-extra.mmd' });
    assert.deepEqual(log(old).slice(0, 3), ['Remove DAG graph-third.mmd from the Neo projects page', 'Make extra the default DAG from the Neo projects page', 'Add DAG third from the Neo projects page']);

    // Saves at the same moment, and status reads, never race for the Git index
    const many = await Promise.all([...'abcdef'].map(n => send('agent', { project: 'old', name: `p-${n}`, text: `---\nname: p-${n}\ndescription: x\n---\n` }))
      .concat([a.get('api/status'), a.post('api/project', { name: 'old' })]));
    assert.deepEqual(many.slice(0, 6).map(x => [x.status, x.body.committed]), Array(6).fill([200, true]));
    // An agent file that was never committed can still be deleted
    fs.writeFileSync(path.join(old, 'agents/loose.agent.md'), '---\nname: loose\ndescription: x\n---\n');
    r = await send('agent-delete', { project: 'old', name: 'loose' });
    assert.deepEqual([r.status, r.body.committed], [200, true]);

    // Delete: needs the name typed back, then goes to the Trash with its history
    assert.equal((await send('delete', { name: 'zz-test' })).status, 422);
    assert.equal((await send('delete', { name: 'half', confirm: 'half' })).status, 404);
    r = await send('delete', { name: 'zz-test', confirm: 'zz-test' });
    assert.equal(r.status, 200);
    assert.ok(!fs.existsSync(dir));
    assert.ok(fs.existsSync(path.join(r.body.trash, '.git')));
    assert.deepEqual(r.body.projects.map(x => x.name), ['old']);
    assert.equal((await a.post('api/project', { name: 'zz-test' })).status, 404);
    assert.equal((await send('nope', {})).status, 422);
  } finally { await a.stop(); a.remove(); fs.rmSync(root, { recursive: true, force: true }); }
});
