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
  if (command === 'update') pictures.clear();
  render(); if (command === 'settings') renderSettings();
  return state;
}
const act = promise => promise.catch(e => { toast(e.message); throw e; });

const peso = v => `${v < 0 ? '−' : ''}₱${Math.abs(v).toLocaleString()}`;
const link = (url, text) => el('a', { href: url, target: '_blank', rel: 'noreferrer noopener', textContent: text });
const pictures = new Map();
function picture(id, n, url, alt) {
  const img = el('img', { alt });
  const key = `${id}/${n}`;
  if (!pictures.has(key)) pictures.set(key, call('image', { method: 'POST', headers: { ...HEADERS, 'content-type': 'application/json' }, body: JSON.stringify({ id, n }) }).then(r => r.data));
  pictures.get(key).then(data => { img.src = data; }, () => { pictures.delete(key); img.alt = '图片拿不到，点开原页看'; });
  return el('a', { href: url, target: '_blank', rel: 'noreferrer noopener' }, img);
}
function figures(item) {
  const d = item.demand;
  const sold = d && el('figure', {}, d.image ? picture(item.id, 'demand', d.url, `在卖的 ${item.name}`) : null,
    el('figcaption', {}, d.url ? link(d.url, '在卖的 ↗') : '在卖的', ` ${d.platform ?? ''} ${d.price_text ?? ''} ${d.logistics ?? ''}`));
  const offers = item.offers.map((o, n) => el('figure', {}, o.image ? picture(item.id, String(n), o.url, `${o.platform} 货源`) : null,
    el('figcaption', {}, link(o.url, `${o.platform} 货源 ↗`), ` ${o.price_text ?? ''}`),
    o.invest_cny != null && el('div', { className: `offer ${o.profit_php < 0 ? 'bad' : 'good'}` }, `投入 ¥${o.invest_cny.toLocaleString()}（${o.qty} 件）`, el('br'), `单件 ${peso(o.profit_php)}`)));
  return el('div', { className: 'pictures' }, sold, ...offers);
}
function stat(label, value, sub, tone) {
  return el('div', { className: `stat ${tone ?? ''}` }, el('span', { textContent: label }), el('b', { textContent: value }), el('span', { textContent: sub }));
}
function editor(item) {
  const field = (label, name) => el('label', {}, label, el('input', { name, type: 'number', min: 0, step: 'any', value: item[name] ?? '' }));
  const form = el('form', { className: 'edit' }, field('售价 ₱', 'price_php'), field('进价 ¥', 'cost_cny'), field('最低进价 ¥', 'cost_low_cny'),
    field('重量 g', 'weight_g'), field('日销', 'sales_day'), field('达人佣金 %', 'affiliate_pct'), el('button', { textContent: '保存' }));
  form.onsubmit = e => {
    e.preventDefault();
    act(run('update', { id: item.id, ...Object.fromEntries(new FormData(form)) })).then(() => toast('已保存'), () => {});
  };
  return fold(`edit-${item.id}`, '改数据', form);
}
function fold(key, title, body) {
  const node = el('details', { open: open.has(key) }, el('summary', { textContent: title }), body);
  node.ontoggle = () => { if (node.open) open.add(key); else open.delete(key); };
  return node;
}

function card(item) {
  const box = el('input', { type: 'checkbox', checked: picked.has(item.id), ariaLabel: `勾选 ${item.name}` });
  box.onchange = () => { if (box.checked) picked.add(item.id); else picked.delete(item.id); renderBar(); };
  const m = item.money, s = state.settings, known = !m.missing.length;
  const tone = known ? (m.profit_php < 0 ? 'bad' : m.margin_pct >= s.min_margin_pct ? 'good' : '') : '';
  const stats = known ? el('div', { className: 'stats' },
    stat(`投入（${s.test_qty} 件）`, `¥${m.invest_cny}`, `约 ${peso(m.invest_php)}`),
    stat('单件利润（估）', peso(m.profit_php), `利润率 ${m.margin_pct}%`, tone),
    stat(`卖完 ${s.test_qty} 件`, peso(m.batch_profit_php), `约 ${m.batch_profit_php < 0 ? '−' : ''}¥${Math.abs(Math.round(m.batch_profit_php / s.fx_php_per_cny))}`, tone))
    : el('p', { className: 'warn', textContent: `算不了利润：缺${m.missing.join('、')}` });
  const facts = known && [`成交均价 ${peso(item.price_php)}`, item.sales_day != null && `日销 ${item.sales_day.toLocaleString()}`,
    m.price_needed_php != null && `要赚到 ${s.min_margin_pct}% 需卖 ${peso(m.price_needed_php)}`,
    item.cheapest_profit_php != null && `若按最低进价 ¥${item.cost_low_cny}：单件 ${peso(item.cheapest_profit_php)}`,
    m.affiliate_profit_php != null && `请达人带货（佣金 ${item.affiliate_pct}%）：单件 ${peso(m.affiliate_profit_php)}`,
    m.break_even_extra_php != null && (m.break_even_extra_php < 0 ? '续重价再低也亏' : `续重价低于 ₱${m.break_even_extra_php}/10g 才不亏`)].filter(Boolean).join(' · ');
  const node = el('article', { className: 'item' },
    el('label', { className: 'title' }, box, el('h2', { textContent: item.name }),
      item.decision !== 'pending' && el('span', { className: 'tag decision', textContent: NAMES[item.decision] }),
      ...item.stops.map(t => el('span', { className: 'tag stop', textContent: t }))),
    figures(item), stats,
    facts && el('div', { className: 'facts', textContent: facts }),
    el('div', { className: 'facts', textContent: [item.note, item.reason && `理由：${item.reason}`, item.demand?.seen && `数据日期 ${item.demand.seen}`].filter(Boolean).join(' · ') }),
    known && fold(`cost-${item.id}`, '每件怎么算的', el('table', {}, ...[...m.lines, ['利润', m.profit_php]].map(([name, v]) => el('tr', {}, el('td', { textContent: name }), el('td', { textContent: peso(v) }))))),
    editor(item));
  Object.assign(node.dataset, { decision: item.decision, id: item.id });
  return node;
}

function renderBar() {
  $('#picked').textContent = picked.size ? `已勾选 ${picked.size} 个` : '没有勾选';
  for (const b of document.querySelectorAll('[data-decide]')) b.disabled = !picked.size;
}
function render() {
  const { counts, items } = state;
  $('#summary').textContent = `菲律宾 · TikTok Shop · 候选 ${items.length} · 要测 ${counts.test} · 要测的投入 ¥${state.invest_test_cny}`;
  const shaky = state.params.filter(p => p.kind === '未核实' && !p.changed);
  $('#warn').hidden = !shaky.length;
  $('#warn').textContent = shaky.length ? `利润是估算：${shaky.map(p => `${p.name}（现按 ${p.value}）`).join('、')}还没有官方数字。在“数据从哪来”里可以改。` : '';
  $('#ruled').textContent = state.ruled_out;
  $('#sources').replaceChildren(...state.sources.map(x => el('li', {}, `${x.what}：`, link(x.url, `${x.where} ↗`), `。${x.how}`)));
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
  $('#settings').replaceChildren(...state.params.map(p => el('label', {}, p.name,
    el('input', { name: p.key, type: 'number', min: 0, step: 'any', value: p.value }),
    el('span', {}, `${p.changed ? '你改过' : p.kind} · `, p.url ? link(p.url, p.note) : p.note))),
    el('button', { textContent: '保存' }));
}

$('#settings').onsubmit = e => {
  e.preventDefault();
  act(run('settings', Object.fromEntries(new FormData(e.target)))).then(() => toast('已重新计算'), () => {});
};
$('#add').onsubmit = e => {
  e.preventDefault();
  act(run('add', Object.fromEntries(new FormData(e.target)))).then(() => { e.target.reset(); toast('已加入'); }, () => {});
};
for (const b of document.querySelectorAll('[data-decide]')) b.onclick = () =>
  act(run('decide', { ids: [...picked], decision: b.dataset.decide, reason: $('#reason').value })).then(() => { picked.clear(); $('#reason').value = ''; render(); }, () => {});

const number = { type: ['number', 'null'] }, text = { type: 'string' };
const item = { name: text, note: text, price_php: number, cost_cny: number, cost_low_cny: number, weight_g: number, sales_day: number, buyer_ship_php: number, affiliate_pct: number,
  demand_url: text, supplier_url: text, image_url: text, flags: { type: 'array', items: { enum: ['cert', 'season', 'brand', 'restricted'] } } };
const schema = (properties, required = []) => ({ type: 'object', properties, required, additionalProperties: false });
const TOOLS = [
  ['status', '读取候选商品、投入和利润、数据来源和决定', schema({}), { readOnlyHint: true }, () => load()],
  ['add', '加一个候选商品（只填查到的真实数据）', schema(item, ['name']), {}, a => run('add', a)],
  ['update', '改一个商品的数据', schema({ id: text, ...item }, ['id']), {}, a => run('update', a)],
  ['decide', '给商品做决定：test 测、backup 备选、drop 淘汰、pending 撤回', schema({ ids: { type: 'array', items: text }, decision: { enum: Object.keys(NAMES) }, reason: text }, ['ids', 'decision']), {}, a => run('decide', a)],
  ['settings', '改计算用的费率、运费、试销件数和门槛', schema(Object.fromEntries(['fx_php_per_cny', 'first_10g_php', 'extra_10g_php', 'commission_pct', 'transaction_pct', 'order_fee_php', 'reserve_pct', 'packing_g', 'domestic_cny', 'test_qty', 'min_margin_pct', 'max_weight_g'].map(k => [k, number]))), {}, a => run('settings', a)],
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
