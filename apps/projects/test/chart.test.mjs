import assert from 'node:assert/strict';
import test from 'node:test';
import '../web/owner/project-chart.js';

const P = globalThis.ProjectChart;
const dag = 'flowchart TD\n  %% main\n  intake[agent:intake] --> scout[agent:product-scout]\n  intake --> plain[agent:content]\n  scout --> ops[agent:operations]\n  plain --> ops\n';
const scout = '---\nname: product-scout\n---\n# Scout\n\n## Flow\n\n```mermaid\nflowchart TD\n  start([start]) --> note[action:xhs/research]\n  note --> pick[model: pick 3]\n  pick --> ok{gate: approval}\n  ok -->|changes| pick\n  ok -->|approved| send[action:wechat-bro/send]\n  send --> batch{choice: first batch}\n  batch -->|again| note\n  batch -->|picked| done([done])\n```\n\n## Rules\n\nWords.\n';
const plain = '---\nname: content\n---\n# Content\n\n## Steps\n\n1. Write.\n';

test('reads typed agent charts with loops and named exits', () => {
  const f = P.parseFlow(P.extractFlow(scout), 'agent');
  assert.deepEqual(f.nodes.map(n => [n.id, n.type]), [['start', null], ['note', 'action'], ['pick', 'model'], ['ok', 'gate'], ['send', 'action'], ['batch', 'choice'], ['done', null]]);
  assert.deepEqual(f.edges.filter(e => e.label).map(e => `${e.from}>${e.to}:${e.label}`), ['ok>pick:changes', 'ok>send:approved', 'batch>note:again', 'batch>done:picked']);
  assert.deepEqual(f.problems, []);
  assert.ok(P.parseFlow('flowchart TD\n a{choice: x} --> b[model: y]\n', 'agent').problems.some(p => /name each exit/.test(p.text)));
  assert.ok(P.parseFlow('flowchart TD\n a[agent:a] --> b[agent:b]\n b --> a\n', 'dag').problems.some(p => p.level === 'error'));
});

test('a flowchart is optional: plain agents draw as one box', () => {
  assert.equal(P.extractFlow(plain), null);
  const m = P.compose(dag, { intake: '# no chart', 'product-scout': scout, content: plain });
  assert.equal(m.flows.scout.flow.nodes.length, 7);
  assert.equal(m.flows.plain.flow, null);
  assert.equal(m.flows.ops.missing, true);
  const svg = P.toString(P.render(m));
  assert.match(svg, /data-dag-node="scout"/);
  assert.match(svg, /data-node="scout\/ok"/);
  assert.match(svg, /agent file missing/);
  assert.match(svg, /steps in text, no flowchart/);
  // The page CSP forbids inline styles, so the chart uses classes only.
  assert.doesNotMatch(svg, /style=/);
  const s = P.summary(m);
  assert.deepEqual(s.stages.map(x => [x.id, x.chart ? x.chart.steps.length : null]), [['intake', null], ['scout', 7], ['plain', null], ['ops', null]]);
});

test('marks Relay Task states, the path taken and the current step', () => {
  const m = P.compose(dag, { intake: '', 'product-scout': scout, content: plain, operations: '' });
  const st = P.jobStatus(m.dag, [
    { dagNode: { parentTaskId: '1', nodeId: 'intake', graphHash: 'x', executor: 'model' }, state: 'SUCCEEDED' }, { dagNode: 'scout', state: 'FAILED' }, { dagNode: 'scout', state: 'AWAITING_DECISION' },
    { dagNode: 'plain', state: 'RUNNING' }, { agentName: 'troubleshooter', state: 'RUNNING' },
  ], { 'product-scout': [{ node: 'start', state: 'done' }, { node: 'note', state: 'done' }, { node: 'pick', state: 'done' }, { node: 'ok', state: 'done', exit: 'changes' }, { node: 'pick', state: 'done' }, { node: 'ok', state: 'waiting' }] });
  assert.deepEqual(st.nodes, { intake: 'done', scout: 'waiting', plain: 'running' });
  assert.deepEqual(st.inner.scout.path, ['start', 'note', 'pick', 'ok', 'pick', 'ok']);
  assert.equal(st.inner.scout.states.ok, 'waiting');
  const svg = P.toString(P.render(m, { status: st }));
  assert.match(svg, /class="pc-group pc-s-waiting" data-dag-node="scout"/);
  assert.match(svg, /class="pc-edge taken" data-edge="intake→scout"/);
  assert.match(svg, /class="pc-edge taken" data-edge="scout\/ok→pick"/);
  assert.match(svg, /class="pc-edge" data-edge="scout\/ok→send"/);
  assert.match(svg, /pc-node pc-t-gate pc-s-waiting" data-node="scout\/ok"/);
  assert.equal(P.summary(m, st).stages[1].chart.steps.find(x => x.id === 'ok').state, 'waiting');
});

test('a stage shows its agent title (for example a Chinese name)', () => {
  const titled = scout.replace('name: product-scout\n', 'name: product-scout\ntitle: "选品"\n');
  const m = P.compose(dag, { intake: '---\nname: intake\ntitle: 需求与路线\n---\n# Intake\n', 'product-scout': titled, content: plain });
  assert.equal(m.flows.scout.title, '选品');
  assert.equal(m.flows.plain.title, '');
  const svg = P.toString(P.render(m));
  assert.match(svg, /class="pc-agent"[^>]*>选品</);
  assert.match(svg, /class="pc-agent"[^>]*>需求与路线</);
  assert.match(svg, /class="pc-agent"[^>]*>content</);
  assert.deepEqual(P.summary(m).stages.map(x => x.title), ['需求与路线', '选品', null, null]);
});

test('draws Relay workflow graphs and the JEL: frontmatter, classes, links, dotted edges', () => {
  const src = '---\ntitle: Main\ndescription: entry\n---\nflowchart LR\n  %% comment\n  a["state: queued"] --> b{"guard: ready"}\n  b -->|yes| c["graph: task-lifecycle"]:::exception\n  b -.-> d["action: notify"]\n  click c href "task-lifecycle.mmd" "Task lifecycle"\n  class a,d normal\n  classDef normal fill:#fff\n  linkStyle 0 stroke:#000\n';
  const f = P.parseFlow(src, 'graph');
  assert.equal(f.kind, 'graph');
  assert.equal(f.direction, 'LR');
  assert.deepEqual(f.problems, []);
  assert.deepEqual(f.nodes.map(n => [n.id, n.type, n.detail]), [['a', 'state', 'queued'], ['b', 'guard', 'ready'], ['c', 'graph', 'task-lifecycle'], ['d', 'action', 'notify']]);
  assert.equal(f.nodes.find(n => n.id === 'c').link, 'task-lifecycle.mmd');
  assert.deepEqual(f.nodes.find(n => n.id === 'c').classes, ['exception']);
  assert.deepEqual(f.nodes.find(n => n.id === 'a').classes, ['normal']);
  assert.deepEqual(f.edges.map(e => e.dotted), [false, false, true]);
  const svg = P.toString(P.renderFlow(f));
  assert.match(svg, /pc-node pc-t-graph pc-c-exception pc-link/);
  assert.match(svg, /pc-edge dotted/);
  assert.doesNotMatch(svg, /style=/);
  // Untyped JEL boxes are plain, not dashed "step" placeholders.
  assert.match(P.toString(P.renderFlow(P.parseFlow('flowchart LR\n  t["Build (1m)"] --> u["Done"]\n', 'graph'))), /pc-t-plain/);
});
