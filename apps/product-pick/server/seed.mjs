// Real observations only. Blank means not known yet.
const fm = 'FastMoss 菲律宾日榜（含本土店，单日）';
const day = (id, name, sales_day, price_text, extra = {}) => ({ id, name, sales_day, price_text, source: fm, source_url: 'https://www.fastmoss.com/zh/e-commerce/saleslist?region=PH', seen: '2026-12-31', ...extra });
export const SEED = [
  day('s1', '新年背景布', 22800, '₱138', { price_php: 138, flags: ['season'] }),
  day('s2', '防晒霜 50ml', 22000, '₱142–442', { flags: ['cert', 'restricted'] }),
  day('s3', '穿戴甲', 16100, '₱50–90', { note: '美甲类目资质待查' }),
  day('s4', '纸尿裤 50 片', 14100, '₱209–725', { flags: ['heavy'] }),
  day('s5', '墙贴瓷砖贴', 11800, '₱35–489', { note: '注意体积和重量' }),
  day('s6', '假睫毛', 10900, '₱119–238', { note: '美妆类目资质待查' }),
  { id: 's7', name: '旅行收纳袋六件套', price_text: '竞品 ₱298（搜索摘要，未核实）', price_php: 298, cost_cny: 21.1, weight_g: 350,
    source: '1688 贵雅单件价 + Shopee 竞品摘要', source_url: 'https://detail.1688.com/offer/789692735406.html', seen: '2026-12-30', note: '进价未含到仓运费' },
];
