// Money first: what a test batch costs, what each unit earns, and which rules stop an option.
export const FLAGS = { cert: '需认证', season: '过季', brand: '品牌仿款', restricted: '带电/液体' };
const RAW = 'https://github.com/ChuangHongDeng/tiktok-price-calculator';
const NEWS = 'https://www.tiktokshopglobalselling.com/zh-cn/newsroom/detail/';
/** Every global number with where it comes from; kind tells how far to trust it. */
export const PARAMS = [
  { key: 'fx_php_per_cny', name: '汇率 ₱/¥', value: 9.615, kind: '实查', note: '2026-12-31', url: 'https://open.er-api.com/v6/latest/CNY' },
  { key: 'first_10g_php', name: '直邮起重 ₱/首 10g', value: 8, kind: '官方', note: 'TikTok Shop 跨境官网', url: `${NEWS}7d2c00bc-098a-46aa-9e0a-1e17a152576a` },
  { key: 'extra_10g_php', name: '续重 ₱/每 10g', value: 4.5, kind: '未核实', note: '第三方定价工具的估算；开店后以卖家后台价卡为准', url: RAW },
  { key: 'commission_pct', name: '平台佣金 %', value: 9.1, kind: '官方', note: '官方区间 5.0–9.1%，按上限算', url: `${NEWS}959152de-fcfc-472d-ba0b-26dfd4cb7d58` },
  { key: 'transaction_pct', name: '交易手续费 %', value: 2.24, kind: '官方', note: '基数 = 售价 + 买家运费', url: 'https://seller-ph.tiktok.com/university/essay?knowledge_id=3161439284496130&default_language=en' },
  { key: 'order_fee_php', name: '订单处理费 ₱/单', value: 5, kind: '官方', note: '每笔送达订单', url: `${NEWS}959152de-fcfc-472d-ba0b-26dfd4cb7d58` },
  { key: 'reserve_pct', name: '退货损耗预留 %', value: 5, kind: '假设', note: '我们自己定的' },
  { key: 'packing_g', name: '包装增重 g', value: 5, kind: '假设', note: '打包后要实称' },
  { key: 'domestic_cny', name: '国内到仓运费 ¥/批', value: 8, kind: '假设', note: '供应商包邮门槛不同' },
  { key: 'test_qty', name: '试销件数/款', value: 20, kind: '假设', note: '可改' },
  { key: 'min_margin_pct', name: '最低利润率 %', value: 30, kind: '规则', note: '我们的门槛' },
  { key: 'max_weight_g', name: '重量上限 g', value: 300, kind: '规则', note: '我们的门槛' },
];
export const DEFAULTS = Object.fromEntries(PARAMS.map(p => [p.key, p.value]));
const has = v => typeof v === 'number' && Number.isFinite(v);
const round = v => Math.round(v * 10) / 10;

/** Profit per unit in pesos at a unit cost; lists what is still missing. */
export function money(item, s, cost = item.cost_cny) {
  const missing = [['售价', item.price_php], ['进价', cost], ['重量', item.weight_g]].filter(([, v]) => !has(v)).map(([n]) => n);
  if (missing.length) return { missing };
  const price = item.price_php, qty = s.test_qty, steps = Math.max(0, Math.ceil((item.weight_g + s.packing_g) / 10) - 1);
  const goods = cost * s.fx_php_per_cny, domestic = s.domestic_cny * s.fx_php_per_cny / qty;
  const shipping = s.first_10g_php + steps * s.extra_10g_php;
  const commission = price * s.commission_pct / 100, transaction = (price + (item.buyer_ship_php ?? 0)) * s.transaction_pct / 100;
  const reserve = price * s.reserve_pct / 100;
  const profit = price - goods - domestic - shipping - commission - transaction - s.order_fee_php - reserve;
  const left = 1 - (s.commission_pct + s.transaction_pct + s.reserve_pct + s.min_margin_pct) / 100;
  const needed = left > 0 ? (goods + domestic + shipping + s.order_fee_php + (item.buyer_ship_php ?? 0) * s.transaction_pct / 100) / left : null;
  return {
    missing, profit_php: round(profit), margin_pct: round(profit / price * 100), batch_profit_php: Math.round(profit * qty),
    invest_cny: Math.round((cost * qty + s.domestic_cny) * 100) / 100, invest_php: Math.round((cost * qty + s.domestic_cny) * s.fx_php_per_cny),
    price_needed_php: needed === null ? null : Math.ceil(needed),
    // The extra-weight price at which the unit just breaks even; negative means it loses whatever that price is.
    break_even_extra_php: steps ? round((profit + steps * s.extra_10g_php) / steps) : null,
    affiliate_profit_php: has(item.affiliate_pct) ? round(profit - price * item.affiliate_pct / 100) : null,
    lines: [['售价', price], ['进货', -goods], ['国内运费分摊', -domestic], ['跨境运费', -shipping], ['平台佣金', -commission],
      ['交易手续费', -transaction], ['订单处理费', -s.order_fee_php], ['退货损耗预留', -reserve]].map(([name, v]) => [name, round(v)]),
  };
}

export function assess(item, s) {
  const m = money(item, s);
  const stops = (item.flags ?? []).map(f => FLAGS[f]).filter(Boolean);
  if (has(item.weight_g) && item.weight_g > s.max_weight_g) stops.push('超重');
  if (has(m.profit_php)) { if (m.profit_php < 0) stops.push('亏钱'); else if (m.margin_pct < s.min_margin_pct) stops.push('利润不足'); }
  const cheapest = has(item.cost_low_cny) && item.cost_low_cny !== item.cost_cny ? money(item, s, item.cost_low_cny) : null;
  // Each supplier at its own dearest price and minimum order; weight is taken from the main offer.
  const offers = (item.offers ?? []).map(o => {
    if (!has(o.cost_cny)) return o;
    const qty = Math.max(s.test_qty, o.moq ?? 1), x = money(item, { ...s, test_qty: qty }, o.cost_cny);
    return x.missing.length ? o : { ...o, qty, invest_cny: x.invest_cny, profit_php: x.profit_php };
  });
  return { money: m, offers, cheapest_profit_php: cheapest?.profit_php ?? null, stops };
}
