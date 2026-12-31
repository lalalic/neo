// 选品台: see the candidates, tick some, decide. Every action is also a WebMCP tool.
const API = './api/', HEADERS = { 'x-neo-app': '1' };
const NAMES = { pending: '待定', test: '测', backup: '备选', drop: '淘汰' };
const picked = new Set(), open = new Set();
let state, filter = 'all';

const $ = s => document.querySelector(s);
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children.filter(c => c !== null && c !== undefined && c !== false));
  return node;
};
const toast = text => { $('#toast').textContent = text; $('#toast').hidden = false; clearTimeout(toast.timer); toast.timer = setTimeout(() => { $('#toast').hidden = true; }, 3500); };

async function call(path, options) {
  const r = await fetch(API + path, { credentials: 'same-origin', cache: 'no-store', ...options });
  const answer = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(answer.error || `请求失败 ${r.status}`);
  return answer;
}
async function load() { state = await call('status', { headers: HEADERS }); render(); renderSettings(); return state; }
async function run(command, args) {
  state = await call('command', { method: 'POST', headers: { ...HEADERS, 'content-type': 'application/json' }, body: JSON.stringify({ command, args }) });
  render(); if (command === 'settings') renderSettings();
  return state;
}
const act = promise => promise.catch(e => { toast(e.message); throw e; });

function editor(item) {
  const field = (label, name, value) => el('label', {}, label, el('input', { name, type: 'number', min: 0, step: 'any', value: value ?? '' }));
  const form = el('form', { className: 'edit' },
    field('日销', 'sales_day', item.sales_day), field('售价 ₱', 'price_php', item.price_php),
    field('进价 ¥', 'cost_cny', item.cost_cny), field('重量 g', 'weight_g', item.weight_g),
    ...state.dimensions.map(d => el('label', { title: d.hint }, `${d.name} 0–5`, el('input', { name: `score.${d.id}`, type: 'number', min: 0, max: 5, step: 1,
      value: item.own_scores[d.id] ?? '', placeholder: item.scores[d.id] ? `自动 ${item.scores[d.id].value}` : '未评' }))),
    el('button', { textContent: '保存' }));
  form.onsubmit = e => {
    e.preventDefault();
    const args = { id: item.id, scores: {} };
    for (const [k, v] of new FormData(form)) if (k.startsWith('score.')) args.scores[k.slice(6)] = v; else args[k] = v;
    act(run('update', args)).then(() => toast('已保存'), () => {});
  };
  const details = el('details', { open: open.has(item.id) }, el('summary', { textContent: '打分 / 改数据' }), form);
  details.ontoggle = () => { if (details.open) open.add(item.id); else open.delete(item.id); };
  return details;
}

function card(item) {
  const box = el('input', { type: 'checkbox', checked: picked.has(item.id), ariaLabel: `勾选 ${item.name}` });
  box.onchange = () => { if (box.checked) picked.add(item.id); else picked.delete(item.id); renderBar(); };
  const m = item.margin;
  const facts = [item.sales_day != null && `日销 ${item.sales_day.toLocaleString()}`, item.price_text || (item.price_php != null && `₱${item.price_php}`),
    item.cost_cny != null && `进价 ¥${item.cost_cny}`, item.weight_g != null && `${item.weight_g}g`,
    m.pct != null ? `毛利 ${m.pct}%` : `毛利算不了：缺${m.missing.join('、')}`].filter(Boolean).join(' · ');
  const node = el('article', { className: 'item' }, box,
    el('div', { className: 'score' }, String(item.total), el('small', { textContent: `已评 ${item.rated}/5` })),
    el('div', {},
      el('h2', {}, item.name, item.decision !== 'pending' && el('span', { className: 'tag decision', textContent: NAMES[item.decision] }),
        ...item.stops.map(s => el('span', { className: 'tag stop', textContent: s }))),
      el('div', { className: 'facts', textContent: facts }),
      el('div', { className: 'facts' }, [item.note, item.reason && `理由：${item.reason}`].filter(Boolean).join(' · ')),
      el('div', { className: 'facts' }, item.source_url ? el('a', { href: item.source_url, target: '_blank', rel: 'noreferrer', textContent: item.source || '来源' }) : item.source || '手动添加', ` · ${item.seen ?? ''}`),
      editor(item)));
  Object.assign(node.dataset, { decision: item.decision, id: item.id });
  return node;
}

function renderBar() {
  $('#picked').textContent = picked.size ? `已勾选 ${picked.size} 个` : '没有勾选';
  for (const b of document.querySelectorAll('[data-decide]')) b.disabled = !picked.size;
}
function render() {
  const { counts, settings, items } = state;
  $('#summary').textContent = `菲律宾 · 候选 ${items.length} · 要测 ${counts.test}/${settings.test_target}`;
  $('#rule').textContent = `${state.dimensions.map(d => d.name + settings.weights[d.id]).join(' ')} · 毛利≥${settings.min_margin_pct}% · ≤${settings.max_weight_g}g`;
  $('#filters').replaceChildren(...[['all', `全部 ${items.length}`], ...Object.entries(NAMES).map(([k, v]) => [k, `${v} ${counts[k]}`])].map(([id, label]) => {
    const b = el('button', { textContent: label, ariaPressed: String(filter === id) });
    b.onclick = () => { filter = id; picked.clear(); render(); };
    return b;
  }));
  const shown = items.filter(i => filter === 'all' || i.decision === filter);
  $('#list').replaceChildren(...(shown.length ? shown.map(card) : [el('p', { textContent: '这一栏还没有商品。' })]));
  renderBar();
}
function renderSettings() {
  const s = state.settings;
  const field = (label, name, value) => el('label', {}, label, el('input', { name, type: 'number', min: 0, step: 'any', value: value ?? '', placeholder: '还不知道' }));
  $('#settings').replaceChildren(
    ...state.dimensions.map(d => field(`${d.name}权重`, `weight.${d.id}`, s.weights[d.id])),
    field('最低毛利 %', 'min_margin_pct', s.min_margin_pct), field('重量上限 g', 'max_weight_g', s.max_weight_g),
    field('汇率 ₱/¥', 'fx_php_per_cny', s.fx_php_per_cny), field('起重价 ₱/10g', 'first_10g_php', s.first_10g_php),
    field('续重价 ₱/10g', 'extra_10g_php', s.extra_10g_php), field('平台费率 %', 'fee_pct', s.fee_pct),
    el('button', { textContent: '保存策略' }));
}

$('#settings').onsubmit = e => {
  e.preventDefault();
  const args = { weights: {} };
  for (const [k, v] of new FormData(e.target)) if (k.startsWith('weight.')) args.weights[k.slice(7)] = v; else args[k] = v;
  act(run('settings', args)).then(() => toast('策略已保存'), () => {});
};
$('#add').onsubmit = e => {
  e.preventDefault();
  act(run('add', Object.fromEntries(new FormData(e.target)))).then(() => { e.target.reset(); toast('已加入'); }, () => {});
};
for (const b of document.querySelectorAll('[data-decide]')) b.onclick = () =>
  act(run('decide', { ids: [...picked], decision: b.dataset.decide, reason: $('#reason').value })).then(() => { picked.clear(); $('#reason').value = ''; render(); }, () => {});

const number = { type: ['number', 'null'] }, text = { type: 'string' };
const item = { name: text, sales_day: number, price_php: number, cost_cny: number, weight_g: number, price_text: text, source: text, source_url: text, note: text,
  flags: { type: 'array', items: { enum: ['cert', 'season', 'brand', 'restricted', 'heavy'] } },
  scores: { type: 'object', properties: Object.fromEntries(['demand', 'margin', 'competition', 'fulfilment', 'content'].map(k => [k, number])) } };
const schema = (properties, required = []) => ({ type: 'object', properties, required, additionalProperties: false });
const TOOLS = [
  ['status', '读取策略、候选商品、得分和决定', schema({}), { readOnlyHint: true }, () => load()],
  ['add', '加一个候选商品（只填查到的真实数据）', schema(item, ['name']), {}, a => run('add', a)],
  ['update', '改一个商品的数据或打分', schema({ id: text, ...item }, ['id']), {}, a => run('update', a)],
  ['decide', '给商品做决定：test 测、backup 备选、drop 淘汰、pending 撤回', schema({ ids: { type: 'array', items: text }, decision: { enum: Object.keys(NAMES) }, reason: text }, ['ids', 'decision']), {}, a => run('decide', a)],
  ['settings', '改策略权重、门槛和成本参数', schema({ weights: { type: 'object' }, min_margin_pct: number, max_weight_g: number, test_target: number, fx_php_per_cny: number, first_10g_php: number, extra_10g_php: number, fee_pct: number }), {}, a => run('settings', a)],
];
function registerWebMCP() {
  const mc = document.modelContext || navigator.modelContext;
  if (!mc?.registerTool) return false;
  for (const [name, description, inputSchema, annotations, execute] of TOOLS) {
    try {
      mc.registerTool({ name: `product_pick_${name}`, description, inputSchema, annotations,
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
act(load()).catch(() => { $('#summary').textContent = '打不开数据，请刷新'; });
