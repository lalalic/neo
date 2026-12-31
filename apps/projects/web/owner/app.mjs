// Neo 项目: every Neo Project under NEO_ROOT, and its agents, README and DAGs.
// Every page action is also a WebMCP tool (projects_<verb>) with the same effect.
// Agents built into Agents Relay rather than the project.
const RELAY_AGENTS = new Set(['dag-coordinator']);
const API = './api/', HEADERS = { 'x-neo-app': '1' };
let list = null, current = null, tab = 'chart', chartDag = null, chartExpanded = true;
const PC = globalThis.ProjectChart;

const $ = s => document.querySelector(s);
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children.flat().filter(c => c !== null && c !== undefined && c !== false));
  return node;
};
const SVG = 'http://www.w3.org/2000/svg';
const svg = (tag, attrs = {}, ...children) => {
  const node = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  node.append(...children);
  return node;
};
const toast = text => { $('#toast').textContent = text; $('#toast').hidden = false; clearTimeout(toast.timer); toast.timer = setTimeout(() => { $('#toast').hidden = true; }, 4000); };

async function call(path, body) {
  const options = body === undefined ? { headers: HEADERS } : { method: 'POST', headers: { ...HEADERS, 'content-type': 'application/json' }, body: JSON.stringify(body) };
  const r = await fetch(API + path, { credentials: 'same-origin', cache: 'no-store', ...options });
  const answer = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(answer.error || `请求失败 ${r.status}`);
  return answer;
}
const act = promise => promise.catch(e => { toast(e.message); throw e; });

// ---------- actions (shared by the page and WebMCP) ----------

async function loadList() { list = await call('status'); renderHome(); return list; }
async function open(name) { current = await call('project', { name }); renderProject(); return current; }
async function command(name, args) {
  const answer = await call('command', { command: name, args });
  if (answer.project) { current = answer.project; renderProject(); }
  if (answer.committed === false) toast(`已保存，但没有提交到 Git：${answer.why || '原因不明'}`);
  loadList().catch(() => {});
  return answer;
}
const brief = p => p && ({ name: p.name, title: p.title, dir: p.dir, git: p.git, run: p.run,
  readme: p.readme, agents: p.agents, dags: p.dags.map(d => ({ file: d.file, names: d.names, default: d.default, version: d.version, text: d.text, problems: d.graph.problems })) });

// ---------- routing ----------

function route() {
  const [view, name, pane] = location.hash.replace(/^#/, '').split('/').map(decodeURIComponent);
  $('#home').hidden = !!view; $('#new').hidden = view !== 'new'; $('#project').hidden = view !== 'p';
  if (view === 'p' && name) {
    if (pane) tab = pane;
    if (current?.name !== name) { $('#p-title').textContent = name; $('#p-meta').textContent = '正在打开…'; act(open(name)).catch(() => { $('#p-meta').textContent = '打不开这个项目'; }); }
    else renderProject();
  }
  if (view === 'new') $('#new-where').textContent = list ? `建在 ${list.root}` : '';
  window.scrollTo(0, 0);
}
const go = hash => { if (location.hash === hash) route(); else location.hash = hash; };

// ---------- home ----------

const color = name => `c${[...name].reduce((n, c) => n + c.codePointAt(0), 0) % 7}`;
const ago = when => {
  if (!when) return '还没有提交';
  const days = Math.floor((Date.now() - Date.parse(when)) / 86_400_000);
  return days <= 0 ? '今天改过' : days === 1 ? '昨天改过' : `${days} 天前改过`;
};
function card(p) {
  const facts = el('span', { className: 'facts' },
    el('span', { textContent: `${p.agents} 个 agent` }),
    el('span', { textContent: `${p.dags.length} 个 DAG` }),
    p.runEnabled ? el('span', { textContent: `${p.runs} 次运行` }) : el('span', { textContent: '未启用运行' }),
    el('span', { textContent: ago(p.git.when) }),
    p.git.changes ? el('span', { className: 'warn', textContent: `${p.git.changes} 处未提交` }) : null);
  const button = el('button', { className: 'app', type: 'button' },
    el('span', { className: `symbol ${color(p.name)}`, ariaHidden: 'true', textContent: [...(p.title || p.name)][0].toUpperCase() }),
    el('span', { className: 'name', textContent: p.title }),
    el('span', { className: 'description', textContent: p.title === p.name ? p.detail : `${p.name} · ${p.detail}` }),
    facts, el('span', { className: 'arrow', ariaHidden: 'true', textContent: '→' }));
  button.dataset.project = p.name;
  button.onclick = () => go(`#p/${encodeURIComponent(p.name)}`);
  return el('li', {}, button);
}
function renderHome() {
  $('#intro').textContent = `${list.projects.length} 个项目，自动收集自 ${list.root}`;
  const add = el('button', { className: 'app add', type: 'button', id: 'new-project' }, el('span', { className: 'name', textContent: '＋ 新建项目' }));
  add.onclick = () => go('#new');
  $('#grid').replaceChildren(...list.projects.map(card), el('li', {}, add));
  $('#others').hidden = !list.others.length;
  $('#others-title').textContent = `还有 ${list.others.length} 个文件夹不是完整的 Neo 项目`;
  $('#others-list').replaceChildren(...list.others.map(o => el('li', {}, el('b', { textContent: o.name }), ` 缺 ${o.missing.join('、')}`)));
  if (!$('#new').hidden) $('#new-where').textContent = `建在 ${list.root}`;
}

// ---------- project ----------

function problems(list) {
  if (!list.length) return el('p', { className: 'ok', textContent: '检查通过' });
  return el('ul', { className: 'problems' }, list.map(p => el('li', { className: p.level, textContent: `${p.level === 'error' ? '错误' : '提醒'}：${p.line ? `第 ${p.line} 行 ` : ''}${p.text}` })));
}
function diagram(graph, agents) {
  const W = 150, H = 40, GX = 36, GY = 46, across = graph.direction === 'LR' || graph.direction === 'RL';
  const levels = new Map();
  for (const n of graph.nodes) levels.set(n.level, [...(levels.get(n.level) ?? []), n]);
  const place = new Map(); let wide = 0, deep = 0;
  for (const [level, nodes] of levels) nodes.forEach((n, i) => {
    const x = across ? level * (W + GY + 20) : i * (W + GX), y = across ? i * (H + GX) : level * (H + GY);
    place.set(n.id, { x: x + 12, y: y + 12 }); wide = Math.max(wide, x + W + 24); deep = Math.max(deep, y + H + 24);
  });
  const known = new Set(agents.map(a => a.name)), parts = [];
  for (const [a, b] of graph.edges) {
    const p = place.get(a), q = place.get(b); if (!p || !q) continue;
    const [x1, y1, x2, y2] = across ? [p.x + W, p.y + H / 2, q.x, q.y + H / 2] : [p.x + W / 2, p.y + H, q.x + W / 2, q.y];
    const angle = Math.atan2(y2 - y1, x2 - x1), s = 7;
    parts.push(svg('line', { x1, y1, x2, y2 }), svg('polygon', { points: [[x2, y2], [x2 - s * Math.cos(angle - .4), y2 - s * Math.sin(angle - .4)], [x2 - s * Math.cos(angle + .4), y2 - s * Math.sin(angle + .4)]].map(v => v.join(',')).join(' ') }));
  }
  for (const n of graph.nodes) {
    const { x, y } = place.get(n.id), cut = t => t.length > 20 ? t.slice(0, 19) + '…' : t;
    const kind = n.agent ? ((known.has(n.agent) || RELAY_AGENTS.has(n.agent)) ? 'local' : 'missing') : 'missing';
    parts.push(svg('g', {}, svg('title', {}, n.agent ? `${n.id} → agent:${n.agent}` : n.id),
      svg('rect', { x, y, width: W, height: H, rx: 9, class: kind }),
      svg('text', { x: x + 10, y: y + 17 }, cut(n.agent ?? n.label)), svg('text', { x: x + 10, y: y + 31, class: 'sub' }, cut(n.id))));
  }
  return el('div', { className: 'diagram' }, svg('svg', { width: Math.max(wide, 200), height: Math.max(deep, 64), role: 'img', 'aria-label': `DAG，${graph.nodes.length} 个节点` }, ...parts));
}

function dagPanel(d) {
  const p = current, name = d.names.length ? d.names.join(' / ') : (d.file === 'graph.mmd' ? '默认' : '未登记');
  const area = el('textarea', { name: 'text', rows: Math.min(24, Math.max(6, d.text.split('\n').length + 1)), spellcheck: false, value: d.text });
  const view = el('div', {}, diagram(d.graph, p.agents), problems(d.graph.problems));
  let timer;
  area.oninput = () => { clearTimeout(timer); timer = setTimeout(() => call('check', { text: area.value }).then(g => view.replaceChildren(diagram(g, p.agents), problems(g.problems)), () => {}), 300); };
  const form = el('form', { className: 'stack' }, area, el('div', { className: 'row' }, el('button', { className: 'primary', textContent: '保存 DAG' })));
  form.onsubmit = e => { e.preventDefault(); act(command('dag', { project: p.name, file: d.file, text: area.value, version: d.version })).then(() => toast(`${d.file} 已保存`), () => {}); };
  const tools = [];
  if (d.names.length && !d.default && p.run.declared) {
    const b = el('button', { type: 'button', textContent: '设为默认' });
    b.onclick = () => act(command('dag-default', { project: p.name, name: d.names[0] })).then(() => toast(`默认 DAG 改成 ${d.names[0]}`), () => {});
    tools.push(b);
  }
  if (!d.declared && p.run.declared) {
    const b = el('button', { type: 'button', textContent: '登记到 project.run.json' });
    b.onclick = () => { const n = prompt('给这个 DAG 起个名字', d.file.replace(/^graph-|\.mmd$/g, '')); if (n) act(command('dag-add', { project: p.name, name: n, file: d.file })).then(() => toast('已登记'), () => {}); };
    tools.push(b);
  }
  if (d.file !== 'graph.mmd') {
    const b = el('button', { type: 'button', className: 'danger', textContent: '删除' });
    b.onclick = () => { if (confirm(`删除 ${d.file}${d.names.length ? `（${d.names.join('、')}）` : ''}？可以从项目的 Git 历史里找回。`)) act(command('dag-remove', { project: p.name, file: d.file })).then(() => toast(`${d.file} 已删除`), () => {}); };
    tools.push(b);
  }
  const section = el('section', { className: 'panel' },
    el('div', { className: 'head' }, el('h2', { textContent: name }), el('span', { className: 'tag', textContent: d.file }),
      d.default ? el('span', { className: 'tag on', textContent: '默认' }) : null,
      d.declared ? null : el('span', { className: 'tag warn', textContent: '没登记，跑不到' }),
      el('span', { className: 'spacer' }), ...tools),
    view, form);
  section.dataset.dag = d.file;
  return section;
}
function dagAdder() {
  const p = current;
  if (!p.run.declared) return el('p', { className: 'muted', textContent: '这个项目没有 project.run.json，所以只有 graph.mmd 这一个 DAG。要加具名 DAG，先给它加上 project.run.json（见 neo-project skill 的 Run contract）。' });
  const input = el('input', { name: 'name', required: true, pattern: '[a-z][a-z0-9\\-]*', placeholder: '例如 growth', autocomplete: 'off' });
  const form = el('form', { className: 'panel row', id: 'dag-add' }, el('label', {}, '加一个具名 DAG（新建 graph-名字.mmd）', input), el('button', { textContent: '加' }));
  form.onsubmit = e => { e.preventDefault(); act(command('dag-add', { project: p.name, name: input.value.trim() })).then(() => toast(`已加 DAG ${input.value.trim()}`), () => {}); };
  return form;
}
function agentPanel(a) {
  const p = current, area = el('textarea', { name: 'text', rows: Math.min(28, Math.max(8, a.text.split('\n').length + 1)), spellcheck: false, value: a.text });
  const used = p.dags.filter(d => d.graph.nodes.some(n => n.agent === a.name)).map(d => d.names.join('/') || d.file);
  const chart = el('div', { className: 'agent-chart' });
  const drawAgent = text => chart.replaceChildren(...agentChart(text));
  drawAgent(a.text);
  let timer;
  area.oninput = () => { clearTimeout(timer); timer = setTimeout(() => drawAgent(area.value), 250); };
  const save = el('form', { className: 'stack' }, area, el('div', { className: 'row' }, el('button', { className: 'primary', textContent: '保存' })));
  save.onsubmit = e => { e.preventDefault(); act(command('agent', { project: p.name, name: a.name, text: area.value, version: a.version })).then(() => toast(`${a.name} 已保存`), () => {}); };
  const del = el('button', { type: 'button', className: 'danger', textContent: '删除', disabled: used.length > 0, title: used.length ? `${used.join('、')} 还在用` : '' });
  del.onclick = () => { if (confirm(`删除 agent ${a.name}？可以从项目的 Git 历史里找回。`)) act(command('agent-delete', { project: p.name, name: a.name })).then(() => toast(`${a.name} 已删除`), () => {}); };
  const box = el('details', { className: 'panel' },
    el('summary', {}, el('b', { textContent: a.name }), a.type ? ` · ${a.type}` : '', a.extends ? ` · extends ${a.extends}` : '', a.description ? ` — ${a.description}` : ''),
    el('p', { className: 'muted', textContent: used.length ? `用在：${used.join('、')}` : '还没有 DAG 用它' }),
    chart, save, el('div', { className: 'row' }, del));
  box.dataset.agent = a.name;
  return box;
}
// ---------- whole chart: the DAG with each agent's own flowchart inside ----------

const agentTexts = p => Object.fromEntries(p.agents.map(a => [a.name, a.text]));
const problemList = items => items.length ? problems(items) : null;
function agentChart(text) {
  const flow = PC.extractFlow(text);
  if (!flow) return [el('p', { className: 'muted', textContent: '没有流程图（可选）。要画的话，在 ## Flow 下面加一段 mermaid flowchart。' })];
  const parsed = PC.parseFlow(flow, 'agent');
  return [el('div', { className: 'project-chart-scroll' }, PC.toDom(PC.renderFlow(parsed), document)), problemList(parsed.problems)];
}
function chartModel(p, file) {
  const d = p.dags.find(x => x.file === file) || p.dags.find(x => x.default) || p.dags[0];
  if (!d) return null;
  const model = PC.compose(d.text, agentTexts(p));
  // A one-stage DAG run by Relay's agent coordinator walks the project's main DAG: draw that.
  const walker = model.dag.nodes.length === 1 && RELAY_AGENTS.has(model.dag.nodes[0].detail);
  const main = walker && (p.dags.find(x => x.default && x !== d) || p.dags.find(x => x !== d));
  if (main) return { dag: d, walker: true, model: PC.compose(main.text, agentTexts(p)), main };
  return { dag: d, model };
}
function renderChart() {
  const p = current; if (!p || !PC) return;
  const pick = $('#chart-dag');
  if (!p.dags.some(d => d.file === chartDag)) chartDag = (p.dags.find(d => d.default) || p.dags[0])?.file ?? null;
  pick.replaceChildren(...p.dags.map(d => el('option', { value: d.file, textContent: d.names.length ? `${d.names.join(' / ')} · ${d.file}` : d.file, selected: d.file === chartDag })));
  const c = chartModel(p, chartDag);
  if (!c) { $('#chart').replaceChildren(el('p', { className: 'muted', textContent: '这个项目还没有 DAG' })); return; }
  const { model } = c;
  const charted = Object.values(model.flows).filter(f => f.flow).length;
  const collapsed = chartExpanded ? new Set() : new Set(model.dag.nodes.map(n => n.id));
  const svgNode = PC.toDom(PC.render(model, { collapsed }), document);
  // A click on a stage opens its agent.
  svgNode.addEventListener('click', e => {
    const g = e.target.closest('[data-agent]'); if (!g) return;
    openAgent(g.getAttribute('data-agent'));
  });
  $('#chart').replaceChildren(svgNode);
  $('#chart-expand').setAttribute('aria-pressed', String(chartExpanded));
  $('#chart-expand').textContent = chartExpanded ? '只看 DAG' : '展开 agent 流程图';
  $('#chart-note').textContent = (c.walker ? `这个 DAG 由 Agents Relay 的 dag-coordinator agent 按 ${c.main.file} 一个阶段一个阶段地做，用同一个运行目录再跑一次会从上次停下的地方继续。` : '')
    + `${model.dag.nodes.length} 个阶段，${charted} 个 agent 有自己的流程图。点一个阶段去改它的 agent。`;
  const issues = [...model.dag.problems, ...Object.entries(model.flows).flatMap(([id, f]) => [
    ...(f.missing && !RELAY_AGENTS.has(f.agent) ? [{ level: 'warn', line: null, text: `${id}：找不到 agents/${f.agent}.agent.md` }] : []),
    ...(f.flow ? f.flow.problems.map(x => ({ ...x, line: null, text: `${f.agent}：${x.text}` })) : [])])];
  $('#chart-problems').replaceChildren(problems(issues));
}
function openAgent(name) {
  tab = 'agents'; renderProject();
  const box = document.querySelector(`[data-agent="${CSS.escape(name)}"]:not(g)`);
  if (box) { box.open = true; box.scrollIntoView({ block: 'start' }); }
}
$('#chart-dag').onchange = e => { chartDag = e.target.value; renderChart(); };
$('#chart-expand').onclick = () => { chartExpanded = !chartExpanded; renderChart(); };

function renderProject() {
  const p = current; if (!p) return;
  $('#p-title').textContent = p.title;
  $('#p-meta').textContent = [p.dir, p.git.branch && `分支 ${p.git.branch}`, p.git.subject && `最近提交：${p.git.subject}（${ago(p.git.when)}）`,
    p.git.changes && `${p.git.changes} 处未提交`, p.runEnabled ? `${p.runs} 次运行` : '没有 project.run.json'].filter(Boolean).join(' · ');
  for (const b of document.querySelectorAll('#tabs button')) b.setAttribute('aria-pressed', String(b.dataset.tab === tab));
  for (const pane of document.querySelectorAll('[data-pane]')) pane.hidden = pane.dataset.pane !== tab;
  $('#dags').replaceChildren(...p.dags.map(dagPanel), dagAdder());
  renderChart();
  $('#agents').replaceChildren(...(p.agents.length ? p.agents.map(agentPanel) : [el('p', { className: 'muted', textContent: '还没有 agent' })]));
  const readme = $('#readme').elements.text; if (document.activeElement !== readme) readme.value = p.readme.text;
  $('#delete-note').textContent = `要删除的是 ${p.dir}${p.runs ? `，里面有 ${p.runs} 次运行记录` : ''}。`;
  $('#delete').elements.confirm.placeholder = p.name;
}

// ---------- forms ----------

for (const b of document.querySelectorAll('#tabs button')) b.onclick = () => { tab = b.dataset.tab; go(`#p/${encodeURIComponent(current.name)}/${tab}`); };
$('#create').onsubmit = e => {
  e.preventDefault();
  const args = Object.fromEntries(new FormData(e.target));
  act(command('create', args)).then(r => { e.target.reset(); toast(`${r.project.name} 建好了`); tab = 'dags'; go(`#p/${encodeURIComponent(r.project.name)}`); }, () => {});
};
$('#readme').onsubmit = e => { e.preventDefault(); act(command('readme', { project: current.name, text: e.target.elements.text.value, version: current.readme.version })).then(() => toast('README 已保存'), () => {}); };
$('#agent-add').onsubmit = e => {
  e.preventDefault();
  const name = e.target.elements.name.value.trim();
  act(command('agent', { project: current.name, name })).then(() => { e.target.reset(); toast(`已加 agent ${name}`); setTimeout(() => { const box = document.querySelector(`[data-agent="${CSS.escape(name)}"]`); if (box) { box.open = true; box.scrollIntoView({ block: 'center' }); } }); }, () => {});
};
$('#delete').onsubmit = e => {
  e.preventDefault();
  const name = current.name;
  act(command('delete', { name, confirm: e.target.elements.confirm.value.trim() })).then(r => { e.target.reset(); current = null; toast(`${name} 已移到废纸篓`); list = r; go('#'); renderHome(); }, () => {});
};
for (const a of document.querySelectorAll('a.back')) a.onclick = e => { e.preventDefault(); go('#'); };
window.addEventListener('hashchange', route);

// ---------- WebMCP ----------

const text = { type: 'string' }, project = { type: 'string', description: '项目名（文件夹名）' };
const obj = (properties, required) => ({ type: 'object', properties, required });
const READ = { readOnlyHint: true }, CHANGE = { readOnlyHint: false }, DESTROY = { readOnlyHint: false, destructiveHint: true };
// A tool call never changes the address: the browser counts that as a navigation
// and drops the tool's answer. It shows its result in place instead.
function reveal(name, pane) {
  if (pane) tab = pane;
  $('#home').hidden = !!name; $('#new').hidden = true; $('#project').hidden = !name;
  if (name && current?.name === name) renderProject(); else if (!name) renderHome();
}
const show = async (name, pane) => { if (current?.name !== name) current = await call('project', { name }); reveal(name, pane); };
const TOOLS = [
  ['list', '列出 NEO_ROOT 下所有 Neo 项目（以及缺文件的 Git 文件夹）', obj({}), READ, async () => { const l = await loadList(); return l; }],
  ['get', '打开一个项目，返回 README、agents、DAG 的全文和 version（保存时要带 version）', obj({ name: project }, ['name']), READ,
    async ({ name }) => { current = await call('project', { name }); reveal(name); return brief(current); }],
  ['create', '新建一个 Neo 项目（文件夹、README、AGENTS.md、graph.mmd、第一个 agent、git init 并提交）', obj({ name: project, title: text, description: text, agent: { type: 'string', description: '第一个 agent 的名字，默认 main' } }, ['name']), CHANGE,
    async args => { const r = await command('create', args); tab = 'dags'; reveal(r.project.name); return brief(r.project); }],
  ['delete', '把整个项目文件夹移到废纸篓。confirm 必须等于项目名', obj({ name: project, confirm: text }, ['name', 'confirm']), DESTROY,
    async args => { const r = await command('delete', args); current = null; list = r; reveal(null); return { removed: r.removed, trash: r.trash }; }],
  ['readme_save', '保存 README.md 全文', obj({ project, text, version: text }, ['project', 'text', 'version']), CHANGE,
    async args => { await show(args.project, 'readme'); const r = await command('readme', args); return { committed: r.committed, readme: r.project.readme }; }],
  ['agent_save', '新建或保存 agents/<name>.agent.md 全文（frontmatter 的 name 要等于 name）。改已有的要带 version；不给 text 就建一个空白的', obj({ project, name: text, text, version: text }, ['project', 'name']), CHANGE,
    async args => { await show(args.project, 'agents'); const r = await command('agent', args); return { committed: r.committed, agent: r.project.agents.find(a => a.name === args.name) }; }],
  ['agent_delete', '删除一个没有被任何 DAG 用到的 agent', obj({ project, name: text }, ['project', 'name']), DESTROY,
    async args => { await show(args.project, 'agents'); const r = await command('agent-delete', args); return { committed: r.committed, agents: r.project.agents.map(a => a.name) }; }],
  ['dag_check', '检查一段 Mermaid DAG，不保存：节点、边、问题', obj({ text }, ['text']), READ, args => call('check', args)],
  ['chart_get', '取项目的全图：DAG 的每个阶段、它的 agent，以及该 agent 自己的流程图（步骤、类型、出口、问题）。没有流程图的 agent chart 为 null。可选 file 选 DAG', obj({ project, file: text }, ['project']), READ,
    async ({ project: name, file }) => { await show(name, 'chart'); if (file) { chartDag = file; renderChart(); } const c = chartModel(current, file || chartDag); return c ? { file: c.dag.file, ...PC.summary(c.model) } : { stages: [], problems: [] }; }],
  ['agent_chart_check', '检查一个 agent.md 全文里的流程图（## Flow 下的 mermaid），不保存：步骤、类型、出口、问题。没有流程图也可以（chart 为 null）', obj({ text }, ['text']), READ,
    ({ text: md }) => { const f = PC.extractFlow(md); if (!f) return { chart: null }; const g = PC.parseFlow(f, 'agent'); return { chart: { steps: g.nodes.map(n => ({ id: n.id, type: n.type, text: n.detail })), exits: g.edges, problems: g.problems } }; }],
  ['dag_save', '保存一个 DAG 文件（graph.mmd 或 graph-*.mmd）全文，要带 version；有错误（如有环）会拒绝', obj({ project, file: text, text, version: text }, ['project', 'file', 'text', 'version']), CHANGE,
    async args => { await show(args.project, 'dags'); const r = await command('dag', args); const d = r.project.dags.find(x => x.file === args.file); return { committed: r.committed, version: d.version, problems: d.graph.problems }; }],
  ['dag_add', '加一个具名 DAG：新建 graph-<name>.mmd（可给 text），或用 file 登记一个已有但没登记的图。需要 project.run.json', obj({ project, name: text, file: text, text }, ['project', 'name']), CHANGE,
    async args => { await show(args.project, 'dags'); const r = await command('dag-add', args); return { committed: r.committed, dags: r.project.dags.map(d => ({ file: d.file, names: d.names, default: d.default })) }; }],
  ['dag_remove', '删除一个 DAG 文件和指向它的名字（graph.mmd 和默认 DAG 不能删）', obj({ project, file: text }, ['project', 'file']), DESTROY,
    async args => { await show(args.project, 'dags'); const r = await command('dag-remove', args); return { committed: r.committed, dags: r.project.dags.map(d => ({ file: d.file, names: d.names })) }; }],
  ['dag_default', '设定项目的默认 DAG（project.run.json 的 defaultDag）', obj({ project, name: text }, ['project', 'name']), CHANGE,
    async args => { await show(args.project, 'dags'); const r = await command('dag-default', args); return { committed: r.committed, defaultDag: r.project.run.defaultDag }; }],
];
function registerWebMCP() {
  const mc = document.modelContext || navigator.modelContext;
  if (!mc?.registerTool) return false;
  for (const [name, description, inputSchema, annotations, execute] of TOOLS) {
    try {
      mc.registerTool({ name: `projects_${name}`, description, inputSchema, annotations,
        async execute(args) {
          try { return { content: [{ type: 'text', text: JSON.stringify(await execute(args || {})) }] }; }
          catch (e) { return { isError: true, content: [{ type: 'text', text: String(e?.message || e) }] }; }
        } })?.catch?.(() => {});
    } catch { /* the page works without it */ }
  }
  return true;
}
if (!registerWebMCP()) {
  let tries = 0;
  const timer = setInterval(() => { if (registerWebMCP() || ++tries >= 20) clearInterval(timer); }, 500);
}

route();
act(loadList()).catch(() => { $('#intro').textContent = '打不开项目列表，请刷新'; });
