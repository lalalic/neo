// Observed 2026-12-31. price_php is the real average paid that day (sales amount / units) from FastMoss.
// cost_cny is the dearest variant we would buy; cost_low_cny the cheapest one on the same supplier page.
const FM = 'https://www.fastmoss.com/zh/e-commerce/detail/';
const alibaba = (id, price_text, image, cost_cny, moq) => ({ platform: '1688', price_text, cost_cny, moq, url: `https://detail.1688.com/offer/${id}.html`, image: `https://cbu01.alicdn.com/img/ibank/${image}` });
const yiwu = (id, price_text, image, cost_cny, moq) => ({ platform: '义乌购', price_text, cost_cny, moq, url: `https://www.yiwugo.com/product/detail/${id}.html`, image: `https://ywgimg.yiwugo.com/product/${image}?x-oss-process=image/resize,w_300,h_300` });
const sold = (id, image, fields) => ({ platform: 'FastMoss（TikTok 菲律宾）', url: FM + id, image: `https://s.500fd.com/tt_product/${image}`, seen: '2026-12-31', ...fields });

export const SEED = [
  { id: 's3', name: '穿戴甲', sales_day: 16100, price_php: 50.2, buyer_ship_php: 40, affiliate_pct: 10, cost_cny: 4.8, cost_low_cny: 2, weight_g: 25,
    note: '美甲类目资质待查；在卖链接是跨境店',
    demand: sold('1735851360402113776', '8be2c72bc7094f30a7875f287f33193c~tplv-aphluv4xwc-crop-webp:1920:1920.webp', { price_text: '标价 ₱50–90', logistics: '跨境标准物流' }),
    offers: [alibaba('937511366014', '¥2.00–4.80 · 1 件起 · 25g', 'O1CN01PktUch2Eomx8KfPBF_!!2829568792-0-cib.jpg_460x460q100.jpg_.webp', 4.8, 1),
      yiwu('987873817', '¥2–10.8 · 1 套起', 'shop_289348/normal/987873817/20261231/FK8EClDWlqrvqJsN.jpg', 10.8, 1)] },
  { id: 's6', name: '假睫毛簇', sales_day: 10900, price_php: 119.2, buyer_ship_php: 36, affiliate_pct: 10, cost_cny: 6.89, cost_low_cny: 1.22, weight_g: 53,
    note: '美妆类目资质待查；在卖链接是跨境店；不同规格进价差很多，先选定规格',
    demand: sold('1737129323580524394', 'ccf0762e0c574dd88d51ebacf784d445~tplv-aphluv4xwc-crop-webp:2083:2083.webp', { price_text: '标价 ₱119–238', logistics: '跨境标准物流' }),
    offers: [alibaba('828990430711', '¥1.22（券后）–6.89 · 1 个起 · 53g', 'O1CN015KJryo2H4U6W4EHem_!!2217516359097-0-cib.jpg_460x460q100.jpg_.webp', 6.89, 1),
      yiwu('940696783', '¥1.65 · 1200 个起', 'shop_261414/normal/940696783/20230414/A1vMwpeQrzw0DofO.png', 1.65, 1200)] },
  { id: 's9', name: '宠物降噪耳罩', sales_day: 10700, price_php: 99.5, buyer_ship_php: 32, affiliate_pct: 5, cost_cny: 9, cost_low_cny: 4.99, weight_g: 36,
    note: '在卖链接是本土店；年底放烟花的季节品；货源是同类款，需确认同款', flags: ['season'],
    demand: sold('1736735282191762826', '221f938221e34dddad5936a2509c5028~tplv-aphluv4xwc-crop-webp:800:800.webp', { price_text: '标价 ₱99–151', logistics: '本地标准配送' }),
    offers: [alibaba('966556407514', '¥4.99–9.00 · 1 个起 · 36g', 'O1CN015fk08y2MLUsxkrKv5_!!2219838319811-0-cib.jpg_460x460q100.jpg_.webp', 9, 1),
      yiwu('987397844', '¥6.25 · 1 个起', 'shop_267198/normal/987397844/20261113/oA7xy5dzUKt8LJvj.jpg', 6.25, 1)] },
  { id: 's5', name: '3D 瓷砖贴', sales_day: 11800, price_php: 35, buyer_ship_php: 32, affiliate_pct: 8, cost_cny: 5, cost_low_cny: 4.2, weight_g: 60,
    note: '在卖链接是本土店；¥4.2 要买 5000 块以上',
    demand: sold('1734247410080450287', '9c2b879a4c954755a73a047fb1a85781~tplv-aphluv4xwc-resize-jpeg:800:800.jpeg', { price_text: '标价 ₱35–489', logistics: '本地标准配送' }),
    offers: [alibaba('960131269022', '¥4.20–5.50 · 1 块起 · 60g', 'O1CN01C52uMH1ipBvahZ4Q2_!!2200814594461-0-cib.jpg_460x460q100.jpg_.webp', 5.5, 1),
      yiwu('973369530', '¥1.20 · 4800 个起', 'shop_261290/normal/973369530/20250308/4STlUvvpMdmR3S6M.png', 1.2, 4800)] },
];
export const RULED_OUT = '同一榜单里已按硬规则排除：新年背景布（过季）、防晒霜和私处洗液（需认证、液体）、纸尿裤（超重）。';
// Where to get each kind of data, so the owner can check or refresh it.
export const SOURCES = [
  { what: '卖得怎么样、实际成交价', where: 'FastMoss 销量榜', url: 'https://www.fastmoss.com/zh/e-commerce/saleslist?region=PH', how: '免登录只能看日榜前 10；商品页可直接打开' },
  { what: '进价、重量、起批量', where: '1688', url: 'https://www.1688.com', how: '看商品页价格和“包装信息”重量，搜索页的“新人价”不算' },
  { what: '第二个货源报价', where: '义乌购', url: 'https://www.yiwugo.com', how: '免登录可看价格和起批量' },
  { what: '佣金、运费价卡', where: 'TikTok Shop 卖家后台 / 卖家大学', url: 'https://seller-ph.tiktok.com/university', how: '续重价和子类目佣金要开店后在后台确认' },
];
