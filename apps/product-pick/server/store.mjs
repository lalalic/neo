// The candidates and our decisions, kept in one file in the app's data folder.
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import { fail } from '#service';
import { allowedImage, image } from './images.mjs';
import { RULED_OUT, SEED, SOURCES } from './seed.mjs';
import { assess, DEFAULTS, FLAGS, PARAMS } from './strategy.mjs';

export const DECISIONS = ['pending', 'test', 'backup', 'drop'];
const NUMBERS = ['price_php', 'cost_cny', 'cost_low_cny', 'weight_g', 'sales_day', 'buyer_ship_php', 'affiliate_pct'];
const TEXTS = ['name', 'note'];
const LINKS = ['demand_url', 'supplier_url', 'image_url'];
const number = (v, name, max = 1e9) => {
  if (v === null || v === '') return null;
  const n = Number(v);
  return Number.isFinite(n) && n >= 0 && n <= max ? n : fail(`${name} 要填 0 到 ${max} 的数字`);
};

export function store(folder) {
  const file = `${folder}/state.json`;
  // A damaged file must not be replaced by the seed: that would lose decisions.
  function load() {
    const saved = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : null;
    if (saved?.v === 2) return saved;
    // First run, or a file from the scoring version: fresh data, keeping decisions and own items.
    const old = new Map((saved?.items ?? []).map(i => [i.id, i]));
    const items = structuredClone(SEED).map(i => {
      const o = old.get(i.id);
      return o?.decision && o.decision !== 'pending' ? { ...i, decision: o.decision, reason: o.reason, decided_at: o.decided_at } : i;
    });
    items.push(...(saved?.items ?? []).filter(i => /^p[0-9a-f]{8}$/.test(i.id)));
    return { v: 2, settings: {}, items };
  }
  const save = state => { fs.mkdirSync(folder, { recursive: true, mode: 0o700 }); fs.writeFileSync(`${file}.tmp`, JSON.stringify(state, null, 1), { mode: 0o600 }); fs.renameSync(`${file}.tmp`, file); };
  const settingsOf = state => Object.fromEntries(PARAMS.map(p => [p.key, state.settings[p.key] ?? DEFAULTS[p.key]]));

  function status() {
    const state = load(), settings = settingsOf(state);
    const value = i => i.money.batch_profit_php ?? -Infinity;
    const items = state.items.map(i => ({ decision: 'pending', flags: [], offers: [], ...i, ...assess(i, settings) }))
      .sort((a, b) => (a.decision === 'drop') - (b.decision === 'drop') || Boolean(a.stops.length) - Boolean(b.stops.length) || value(b) - value(a));
    const counts = Object.fromEntries(DECISIONS.map(d => [d, items.filter(i => i.decision === d).length]));
    const invest_test_cny = Math.round(items.filter(i => i.decision === 'test').reduce((sum, i) => sum + (i.money.invest_cny ?? 0), 0) * 100) / 100;
    const params = PARAMS.map(p => ({ ...p, value: settings[p.key], changed: settings[p.key] !== p.value }));
    return { market: 'PH', settings, params, items, counts, invest_test_cny, sources: SOURCES, ruled_out: RULED_OUT };
  }

  // Only pictures that our own data names can be asked for.
  function picture({ id, n }) {
    const item = load().items.find(i => i.id === id) ?? fail('没有这个商品');
    const url = n === 'demand' ? item.demand?.image : item.offers?.[Number(n)]?.image;
    return url ? image(url) : fail('没有图片', 404);
  }

  function fields(item, args) {
    for (const k of NUMBERS) if (k in args) item[k] = number(args[k], k);
    for (const k of TEXTS) if (k in args) item[k] = String(args[k] ?? '').trim().slice(0, 500);
    for (const k of LINKS) if (args[k]) {
      const url = String(args[k]).trim().slice(0, 1000);
      if (!/^https:\/\//.test(url)) fail('链接要以 https:// 开头');
      if (k === 'demand_url') item.demand = { ...item.demand, platform: new URL(url).hostname, url, seen: new Date().toISOString().slice(0, 10) };
      else if (k === 'supplier_url') item.offers = [{ ...item.offers?.[0], platform: new URL(url).hostname, url }, ...(item.offers ?? []).slice(1)];
      else {
        if (!allowedImage(url)) fail('图片只支持 1688、义乌购、FastMoss 的图片链接');
        item.demand = { ...item.demand, image: url };
      }
    }
    if ('flags' in args) item.flags = Array.isArray(args.flags) ? args.flags.filter(f => Object.hasOwn(FLAGS, f)) : fail('flags 要是列表');
  }

  const commands = {
    add(state, args) {
      const item = { id: `p${randomBytes(4).toString('hex')}`, seen: new Date().toISOString().slice(0, 10), decision: 'pending' };
      fields(item, args);
      if (!item.name) fail('先填商品名');
      state.items.push(item);
      return { id: item.id };
    },
    update(state, args) {
      const item = state.items.find(i => i.id === args.id) ?? fail('没有这个商品');
      fields(item, args);
      if (!item.name) fail('商品名不能为空');
      return { id: item.id };
    },
    decide(state, args) {
      if (!DECISIONS.includes(args.decision)) fail('决定只能是 测、备选、淘汰、待定');
      const ids = Array.isArray(args.ids) && args.ids.length ? args.ids : fail('先勾选商品');
      const chosen = ids.map(id => state.items.find(i => i.id === id) ?? fail('没有这个商品'));
      for (const item of chosen) {
        item.decision = args.decision; item.decided_at = new Date().toISOString();
        if (typeof args.reason === 'string') item.reason = args.reason.trim().slice(0, 300);
      }
      return { changed: chosen.length };
    },
    settings(state, args) {
      const next = { ...state.settings };
      for (const { key } of PARAMS) if (key in args) {
        const v = number(args[key], key, 100000);
        if (v === null || v === DEFAULTS[key]) delete next[key]; else next[key] = v;
      }
      if (next.test_qty !== undefined && !(Number.isInteger(next.test_qty) && next.test_qty >= 1)) fail('试销件数要是大于 0 的整数');
      state.settings = next;
      return {};
    },
  };

  function command({ command, args = {} }) {
    if (!Object.hasOwn(commands, command)) fail('不支持的操作');
    const state = load(), result = commands[command](state, args);
    save(state);
    return { ...result, ...status() };
  }
  return { status, command, picture };
}
