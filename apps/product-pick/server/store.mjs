// The candidates and our decisions, kept in one file in the app's data folder.
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import { fail } from '#service';
import { SEED } from './seed.mjs';
import { assess, DEFAULTS, DIMENSIONS, FLAGS } from './strategy.mjs';

export const DECISIONS = ['pending', 'test', 'backup', 'drop'];
const NUMBERS = ['price_php', 'cost_cny', 'weight_g', 'sales_day'];
const TEXTS = ['name', 'price_text', 'source', 'source_url', 'note'];
const number = (v, name, max = 1e9) => {
  if (v === null || v === '') return null;
  const n = Number(v);
  return Number.isFinite(n) && n >= 0 && n <= max ? n : fail(`${name} 要填 0 到 ${max} 的数字`);
};

export function store(folder) {
  const file = `${folder}/state.json`;
  // A damaged file must not be replaced by the seed: that would lose decisions.
  const load = () => fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : { settings: {}, items: structuredClone(SEED) };
  const save = state => { fs.mkdirSync(folder, { recursive: true, mode: 0o700 }); fs.writeFileSync(`${file}.tmp`, JSON.stringify(state, null, 1), { mode: 0o600 }); fs.renameSync(`${file}.tmp`, file); };
  const settingsOf = state => ({ ...DEFAULTS, ...state.settings, weights: { ...DEFAULTS.weights, ...state.settings.weights } });

  function status() {
    const state = load(), settings = settingsOf(state);
    const items = state.items.map(i => ({ decision: 'pending', flags: [], ...i, ...assess(i, settings), own_scores: i.scores ?? {} }))
      .sort((a, b) => (a.decision === 'drop') - (b.decision === 'drop') || Boolean(a.stops.length) - Boolean(b.stops.length) || b.total - a.total);
    const counts = Object.fromEntries(DECISIONS.map(d => [d, items.filter(i => i.decision === d).length]));
    return { settings, dimensions: DIMENSIONS, flags: FLAGS, items, counts };
  }

  function fields(item, args) {
    for (const k of NUMBERS) if (k in args) item[k] = number(args[k], k);
    for (const k of TEXTS) if (k in args) item[k] = String(args[k] ?? '').trim().slice(0, 500);
    if (item.source_url && !/^https:\/\//.test(item.source_url)) fail('来源链接要以 https:// 开头');
    if ('flags' in args) item.flags = Array.isArray(args.flags) ? args.flags.filter(f => Object.hasOwn(FLAGS, f)) : fail('flags 要是列表');
    if ('scores' in args) {
      item.scores ??= {};
      for (const { id } of DIMENSIONS) if (args.scores && id in args.scores) {
        const v = number(args.scores[id], id, 5);
        if (v === null) delete item.scores[id]; else item.scores[id] = v;
      }
    }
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
      for (const k of ['min_margin_pct', 'max_weight_g', 'test_target', 'fx_php_per_cny', 'first_10g_php', 'extra_10g_php', 'fee_pct']) if (k in args) {
        next[k] = number(args[k], k, 100000);
        if (next[k] === null && ['min_margin_pct', 'max_weight_g', 'test_target', 'first_10g_php'].includes(k)) delete next[k];
      }
      if (args.weights) {
        const weights = { ...settingsOf(state).weights };
        for (const { id } of DIMENSIONS) if (id in args.weights) weights[id] = number(args.weights[id], id, 100) ?? 0;
        if (Object.values(weights).reduce((a, b) => a + b, 0) !== 100) fail('五项权重加起来要等于 100');
        next.weights = weights;
      }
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
  return { status, command };
}
