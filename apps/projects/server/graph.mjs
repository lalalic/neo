// Reads a Neo Project Graph (a Mermaid flowchart) far enough to draw it and to
// check what Relay will need: one header, acyclic edges, agent-bound nodes.

const HEADER = /^(flowchart|graph)\s+(TD|TB|BT|LR|RL)\b/;
const SKIP = /^(%%|classDef\b|class\b|style\b|linkStyle\b|click\b|subgraph\b|end\b|direction\b)/;
const ARROW = /\s*(?:-->|-\.->|==>|---|-\.-|===)(?:\|[^|]*\|)?\s*/;
const NODE = /^([A-Za-z_][\w-]*)\s*(\(\[|\[\[|\[\(|\(\(|\[|\(|\{|>)?(.*)$/;
const CLOSE = { '([': '])', '[[': ']]', '[(': ')]', '((': '))', '[': ']', '(': ')', '{': '}', '>': ']' };

function node(text, nodes, problems, line) {
  const m = NODE.exec(text.trim());
  if (!m) { problems.push({ level: 'warn', line, text: `看不懂：${text.trim()}` }); return null; }
  const [, id, open, rest] = m;
  const known = nodes.get(id) ?? { id, label: id, agent: null };
  if (open) {
    const close = CLOSE[open], end = rest.lastIndexOf(close);
    if (end < 0) { problems.push({ level: 'warn', line, text: `${id} 的括号没有闭合` }); return known; }
    const label = rest.slice(0, end).trim().replace(/^"(.*)"$/, '$1');
    known.label = label;
    const agent = /^agent:([\w.-]+)$/.exec(label);
    known.agent = agent ? agent[1] : known.agent;
  }
  nodes.set(id, known);
  return known;
}

/** { direction, nodes: [{id,label,agent,level}], edges: [[from,to]], problems: [{level:'error'|'warn', line, text}] } */
export function parseGraph(text) {
  const nodes = new Map(), edges = [], problems = [];
  const lines = String(text ?? '').split('\n');
  let direction = null;
  lines.forEach((raw, i) => {
    const line = i + 1, body = raw.replace(/%%.*$/, '').trim().replace(/;$/, '');
    if (!body) return;
    if (!direction) {
      const h = HEADER.exec(body);
      if (h) { direction = h[2]; return; }
      problems.push({ level: 'error', line, text: '第一行要是 flowchart TD（或 LR 等方向）' });
      direction = 'TD';
      return;
    }
    if (SKIP.test(body)) return;
    const parts = body.split(ARROW);
    const groups = parts.map(p => p.split(/\s*&\s*/).map(t => node(t, nodes, problems, line)).filter(Boolean));
    for (let g = 1; g < groups.length; g++)
      for (const a of groups[g - 1]) for (const b of groups[g]) edges.push([a.id, b.id]);
  });
  if (!direction) problems.push({ level: 'error', line: null, text: '图是空的：至少要有 flowchart TD 和一个节点' });
  else if (!nodes.size) problems.push({ level: 'error', line: null, text: '图里还没有节点' });

  // Levels by longest path; anything left over sits on a cycle.
  const into = new Map([...nodes.keys()].map(k => [k, 0])), level = new Map();
  for (const [, b] of edges) into.set(b, into.get(b) + 1);
  let ready = [...nodes.keys()].filter(k => !into.get(k));
  ready.forEach(k => level.set(k, 0));
  while (ready.length) {
    const next = [];
    for (const a of ready) for (const [x, b] of edges) if (x === a) {
      level.set(b, Math.max(level.get(b) ?? 0, level.get(a) + 1));
      into.set(b, into.get(b) - 1);
      if (!into.get(b)) next.push(b);
    }
    ready = next;
  }
  const looped = [...nodes.keys()].filter(k => !level.has(k));
  if (looped.length) problems.push({ level: 'error', line: null, text: `有环：${looped.join('、')}。DAG 不能绕回去` });
  for (const n of nodes.values()) if (!n.agent) problems.push({ level: 'warn', line: null, text: `${n.id} 没有绑定 agent（写成 ${n.id}[agent:名字]）` });
  return {
    direction: direction ?? 'TD',
    nodes: [...nodes.values()].map(n => ({ ...n, level: level.get(n.id) ?? 0 })),
    edges, problems,
  };
}
