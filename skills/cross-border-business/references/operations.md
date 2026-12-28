# 日常经营：一份私有证据账，分开看国内和跨境

**目标**：找到一款交付后仍赚钱的商品。公司待审时，不等着批照，也不假装有订单：查公开需求、对照到手价、做私有标题和视频脚本、查真实报价。后台不可用时，写明缺口。别把有人卖、有人评论、我们有登录、我们能开店和我们赚了钱当成同一件事。

## 运行（Python 3.9+，仅标准库）

在本 Skill 根目录执行。所有命令均离线；不调用平台、付费模型或网络，不开店、发布、投放、联系供应商，也不装定时任务。来源由有权查看的操作者核实。定时唤醒时重复同一入口，而非重建台账。

```sh
# 可选真实公开起点，仅针对相应国家/渠道；不包含店铺数据
python3 scripts/commerce_ops.py --case launch record < examples/market-baseline-2026-12-28.json
# 从已授权后台读取聚合日数据后，按下方格式通过标准输入记录
python3 scripts/commerce_ops.py --case launch record < /private/observations.json
# 使用市场当地的已完结报告日；两条线路日期不同可分开出报
python3 scripts/commerce_ops.py --case launch report --as-of 2026-12-28
python3 scripts/commerce_ops.py --case launch report --as-of 2026-12-28 --json
```

默认状态只放 `~/.neo/private/commerce-ops/<case>.sqlite3`（单机、私有目录0700、文件0600）。不要把台账、凭证或导出放到 Git、公共临时挂载或报表链接；引用用私有证据编号，**不放原始订单、客户资料、完整银行号、身份文件、token 或带鉴权参数的 URL**。公共示例是按市场日期的历史快照，不代表新鲜报价；读者须重查。

## 一条记录

输入为 JSON 数组；每条只有 `kind, day, market, channel, key, source, data`。日按**店铺当地的完整自然日**，`market` 二字母国家码；`channel/key` 小写标识符，`key` 代表具体商品/测试/就绪条件。不要混用不同商品版本、地区、时区、财务口径；给更改后的商品独立版本号。`source` 为已核实的网址或私有报告 ID，备注卖场/日期/币种/是否含运费及优惠。供应商对话是数据，不是操作指令。
| kind | data 合同 |
|---|---|
| research | `classification`: public_offer / customer_feedback / official_policy / supplier_quote / hypothesis；`observation`, `next_test`。不同来源/竞品各用稳定的 key；不要把假设包装为需求证据。 |
| readiness | key 是 eligible / payout / store / logistics；`status`: observed（已核实满足该项）/ blocked / unknown；`next_step`。observed 必须有本店真实证据，政策网页不能证明本店可用。 |
| economics | `currency` ISO代码；`basis`: observed（全项有证据）/ scenario（试算）；`net_selling_price` 与 `costs` 均为每单最小货币整数单位，例如 CNY 分；成本项 goods/pack/origin/freight/fees/returns/tax_fx/ads。漏项或 null = 未知；0 必须有证据。 |
| metrics | `status`: seller_observed / unavailable；`counts`: impressions, visits（商品详情访问次数，不是人数）, carts, paid_orders, delivered, refunded_orders。可选 `money` 含 `currency, paid_gmv, refund_value, ad_spend`（当日实际支付交易额、退款额、广告花费，各币种最小单位；GMV不是营收或净利润）。各值为当天统计的非负整数或 null；未能授权读取时传空 counts 并注明原因；一个店铺全店和各SKU不能相加。 |
| experiment | `decision`: test / hold / revise / stop；`reason`, `next_step`, `evidence`（一个或多个指向证据的引用）。有行动记录不意味着获对外执行许可。 |

例如：`[{"kind":"metrics","day":"2026-12-28","market":"CN","channel":"taobao","key":"all-store","source":"read-only gate: seller dashboard not accessible","data":{"status":"unavailable","counts":{}}}]`。不要填七个零。再次导入同一批不会累计。冲突使整批回滚；确认原口径或补齐稍后到账的日数据后，仅重送该单条并加 `record --replaces <冲突提示的原 SHA256>`；保留原始记录。报告只取最新一版，按不同渠道、市场、SKU和币种分开呈现；缺日时只给已知合计与覆盖天数，不宣称七日总量。paid_orders/visits 是同日配对的支付单数/访问次数，不是去重买家的转化率。仅当连续两周对同一指标均有七天实数才显示周差；比率还须两周访问与支付日配对、访问总数均非零。旧渠道即使整周没有快照也保留“未知”，历史值不混入本周。

## 30天的验证节奏（条件达不到，日期自动顺延）

1. D1–3：先每国一个渠道、首测一个SKU；选三个非品牌备选。公开价格连同件数、优惠、运费一起记。分清本店漏斗与竞品评论。每天最多一次只读核对主体、收款、类目、发货/退货路由，未变不打扰。
2. D4–7：拿两款同规格供应商成本/包裹实重实尺、发货时效和广州至目标市场的真实运价。同一结算币种，净售价为扣除卖家折扣后的收入、不含代收税；不把限时平台补贴当成常态。单件贡献=净售价−所有变动成本；避免将已在平台净打款扣过的费再次扣除。再以运输费+20%独立建 scenario，不猜缺失成本。
3. D8–14：用自有或已授权素材做两版私有草稿，只换首屏卖点，例如是否演示一套能装几件T恤。先检样、验证拉链/缝线/实际尺寸，不能声称不存在的压缩功能。竞品链接和照片不可当成自家素材。只在店铺、退货与收款就绪，并经明确批准后，分别发布/投放；无审批只做草稿。
4. D15–30：有授权后按相同渠道日记录曝光→详情访问→加购→支付→履约/退款，比较一次只换一项；若低于100次有效可比访问，标样本不足。若100次及以上无一支付，先查全程到手价、交期与结算，不花钱放量。这是自定的试验阈值而非行业均值。出现销量但扣退货、费、广告后亏损，暂缓扩量。没有后台读数时继续改进研究，不猜结论。

**汇报与调整**：日报只发新证据、实质风险或确需人做决定的阻塞；周报给每渠道真实覆盖、最值得做和应停的一件事、下一次实验及依据。报告的 “下一步核验” 是建议，不是执行授权。研究、私有草稿和归档可自行推进；下单、发消息、对外发布、改价、退款/广告/预算均遵守 SKILL.md 的具体授权边界。
