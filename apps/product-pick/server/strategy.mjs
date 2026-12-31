// Our product selection strategy: hard filters, five weighted scores, margin.
export const DIMENSIONS = [
  { id: 'demand', name: '需求', hint: '销量和增长；默认按日销自动评' },
  { id: 'margin', name: '毛利', hint: '扣掉全部成本；默认按测算自动评' },
  { id: 'competition', name: '竞争', hint: '跨境小店能否卖到月销两三千（手动评）' },
  { id: 'fulfilment', name: '履约', hint: '轻、不易碎、尺码少；默认按重量自动评' },
  { id: 'content', name: '内容', hint: '短视频能否一眼演示（手动评）' },
];
export const FLAGS = { cert: '需认证', season: '过季', brand: '品牌仿款', restricted: '带电/液体', heavy: '超重' };
export const DEFAULTS = {
  market: 'PH', weights: { demand: 25, margin: 30, competition: 20, fulfilment: 15, content: 10 },
  min_margin_pct: 30, max_weight_g: 300, test_target: 20,
  fx_php_per_cny: null, first_10g_php: 8, extra_10g_php: null, fee_pct: null,
};
const has = v => typeof v === 'number' && Number.isFinite(v);
const step = (value, table) => table.find(([limit]) => value >= limit)?.[1] ?? 0;

/** Margin in percent, assuming the seller pays all shipping; lists what is still missing. */
export function margin(item, s) {
  const need = [['price_php', '售价', item.price_php], ['cost_cny', '进价', item.cost_cny], ['weight_g', '重量', item.weight_g],
    ['fx', '汇率', s.fx_php_per_cny], ['extra', '续重价', s.extra_10g_php], ['fee', '平台费率', s.fee_pct]];
  const missing = need.filter(([, , v]) => !has(v)).map(([, name]) => name);
  if (missing.length) return { pct: null, missing };
  const shipping = s.first_10g_php + Math.max(0, Math.ceil(item.weight_g / 10) - 1) * s.extra_10g_php;
  const profit = item.price_php - item.cost_cny * s.fx_php_per_cny - shipping - item.price_php * s.fee_pct / 100;
  return { pct: Math.round(profit / item.price_php * 1000) / 10, shipping_php: Math.round(shipping * 10) / 10, profit_php: Math.round(profit * 10) / 10, missing };
}

export function assess(item, s) {
  const m = margin(item, s), auto = {};
  if (has(item.sales_day)) auto.demand = step(item.sales_day, [[20000, 5], [10000, 4], [3000, 3], [500, 2], [1, 1]]);
  if (has(m.pct)) auto.margin = step(m.pct, [[50, 5], [40, 4], [s.min_margin_pct, 3], [20, 1]]);
  if (has(item.weight_g)) auto.fulfilment = item.weight_g <= 100 ? 5 : item.weight_g <= 200 ? 4 : item.weight_g <= s.max_weight_g ? 3 : 1;
  const scores = {};
  for (const { id } of DIMENSIONS) {
    if (has(item.scores?.[id])) scores[id] = { value: item.scores[id], by: 'me' };
    else if (has(auto[id])) scores[id] = { value: auto[id], by: 'auto' };
  }
  const rated = Object.keys(scores);
  const total = Math.round(rated.reduce((sum, id) => sum + s.weights[id] * scores[id].value / 5, 0));
  const stops = [...new Set([...(item.flags ?? []), ...(has(item.weight_g) && item.weight_g > s.max_weight_g ? ['heavy'] : [])])];
  if (has(m.pct) && m.pct < s.min_margin_pct) stops.push('low_margin');
  return { scores, total, rated: rated.length, stops: stops.map(f => FLAGS[f] ?? '毛利不足'), margin: m };
}
