"""Summarize private observations. Never impute zeros or pool market currencies."""
from collections import defaultdict
from datetime import date, timedelta

COST_KEYS = ("goods", "pack", "origin", "freight", "fees", "returns", "tax_fx", "ads")
METRIC_KEYS = ("impressions", "visits", "carts", "paid_orders", "delivered", "refunded_orders")
MONEY_KEYS = ("paid_gmv", "refund_value", "ad_spend")
GATE_KEYS = ("eligible", "payout", "store", "logistics")


def report(records, as_of, as_json=True):
    end = date.fromisoformat(as_of)
    start = (end - timedelta(days=6)).isoformat()
    prior_start = (end - timedelta(days=13)).isoformat()
    latest, samples, previous, streams = {}, defaultdict(list), defaultdict(list), set()
    for r in records:
        if r["day"] > as_of:
            continue
        stream = r["market"], r["channel"]
        streams.add(stream)
        kind, key = r["kind"], r["key"]
        if kind == "metrics":
            if start <= r["day"]:
                samples[(*stream, key)].append(r)
            elif prior_start <= r["day"] < start:
                previous[(*stream, key)].append(r)
        else:
            latest[(*stream, kind, key)] = r
    result = {"from": start, "through": as_of, "streams": [], "external_writes": False}
    for market, channel in sorted(streams):
        s = {"market": market, "channel": channel, "gates": {}, "metrics": {},
             "economics": {}, "research": [], "experiments": [], "next_checks": []}
        result["streams"].append(s)
        for gate in GATE_KEYS:
            r = latest.get((market, channel, "readiness", gate))
            s["gates"][gate] = ({"status": "unknown", "next_step": "核验后台或一手资料"} if not r
                                else dict(r["data"], source=r["source"], as_of=r["day"]))
        # This is evidence only, not permission to sell, publish or spend.
        for (m, c, kind, key), r in sorted(latest.items()):
            if (m, c) != (market, channel):
                continue
            d = r["data"]
            meta = {"key": key, "as_of": r["day"], "source": r["source"]}
            if kind in ("research", "experiment"):
                s["research" if kind == "research" else "experiments"].append(dict(meta, **d))
            elif kind == "economics":
                missing = [x for x in COST_KEYS if d["costs"].get(x) is None]
                if d["net_selling_price"] is None:
                    missing.append("net_selling_price")
                contribution = None if missing else d["net_selling_price"] - sum(d["costs"].values())
                status = "unknown" if missing else ("nonpositive" if contribution <= 0 else "positive")
                s["economics"][key] = dict(meta, currency=d["currency"], basis=d["basis"],
                                           missing=missing, unit_contribution_minor=contribution, status=status)
        for (m, c, key), days in sorted(samples.items()):
            if (market, channel) != (m, c):
                continue
            totals = {}
            for metric in METRIC_KEYS:
                known = [r["data"]["counts"][metric] for r in days
                         if r["data"]["counts"].get(metric) is not None]
                totals[metric] = {"total": sum(known) if len(known) == 7 else None,
                                  "known_sum": sum(known) if known else None, "days": len(known)}
            # Only compare conversions on days on which BOTH metrics were observed.
            paired = [r["data"]["counts"] for r in days
                      if all(r["data"]["counts"].get(k) is not None for k in ("paid_orders", "visits"))]
            visits = sum(x["visits"] for x in paired)
            orders = sum(x["paid_orders"] for x in paired)
            money_totals = {}
            for currency in sorted({r["data"]["money"]["currency"] for r in days if "money" in r["data"]}):
                money_days = [r["data"]["money"] for r in days if r["data"].get("money", {}).get("currency") == currency]
                money_totals[currency] = {}
                for field in MONEY_KEYS:
                    vals = [v[field] for v in money_days if v.get(field) is not None]
                    money_totals[currency][field] = {"known_sum": sum(vals) if vals else None,
                                                       "days": len(vals), "total": sum(vals) if len(vals)==7 else None}
            prior = [r["data"]["counts"] for r in previous[(m, c, key)]]
            deltas = {}
            for field, this in totals.items():
                last = [v[field] for v in prior if v.get(field) is not None]
                if this["days"] == len(last) == 7:
                    deltas[field] = this["total"] - sum(last)
            old_paired = [v for v in prior if all(v.get(k) is not None for k in ("visits", "paid_orders"))]
            old_visits = sum(v["visits"] for v in old_paired)
            delta_pp = None
            if len(old_paired) == len(paired) == 7 and old_visits and visits:
                delta_pp = 100 * (orders / visits - sum(v["paid_orders"] for v in old_paired) / old_visits)
            s["metrics"][key] = {"totals": totals, "money_by_currency": money_totals,
                                 "wow_count_change": deltas, "wow_orders_per_visit_percentage_points": delta_pp, "paired_days": len(paired),
                                 "paid_orders_per_visit": orders / visits if visits else None,
                                 "sources": [{"day": r["day"], "status": r["data"]["status"],
                                              "source": r["source"]} for r in days]}
        blocked = [g for g, x in s["gates"].items() if x["status"] != "observed"]
        if blocked:
            s["next_checks"].append("开卖条件未齐：" + ", ".join(blocked) + "；可继续竞品、成本和素材研究，不做对外动作。")
        if not s["metrics"]:
            s["next_checks"].append("缺店铺数据来源；只读核验能否导出该渠道日汇总。")
        for key, x in s["metrics"].items():
            counts = [r["data"]["counts"] for r in samples[(market, channel, key)]
                      if all(r["data"]["counts"].get(k) is not None for k in ("visits", "paid_orders"))]
            visits = sum(c["visits"] for c in counts)
            orders = sum(c["paid_orders"] for c in counts)
            if not counts:
                action = "未同时取得访问与支付数据；先补数据，别判零单。"
            elif visits >= 100 and orders == 0:
                action = "至少100次商品访问但零支付；先核验结算/到手价/交期，草拟一项改动，不加预算。"
            elif visits < 100:
                action = "不足100次可比访问；样本不足，不判优劣。"
            else:
                action = "已有付费信号，先核实履约、退款及逐单贡献，再决定是否扩大。"
            s["next_checks"].append(key + "：" + action)
        for key, e in s["economics"].items():
            if e["status"] == "nonpositive" or e["basis"] == "scenario" or e["missing"]:
                s["next_checks"].append(key + "：单件贡献未实证为正，不进入放量。")
    if as_json:
        return result
    lines = [f"# 经营周报 {start} 至 {as_of}", "缺失不是零；各渠道与币种分开。仅记录和分析，不发布、不下单、不投放。"]
    if not result["streams"]:
        lines.append("尚无记录；订单与收入未知。")
    for s in result["streams"]:
        lines.append(f'\n## {s["market"]} / {s["channel"]}')
        for gate, g in s["gates"].items():
            lines.append(f'- {gate}: {g["status"]}；{g["next_step"]}' + (f'（{g["as_of"]}，{g["source"]}）' if "source" in g else ""))
        for r in s["research"]:
            lines.append(f'- {r["key"]} [{r["classification"]}] {r["observation"]} → {r["next_test"]}（{r["as_of"]}，{r["source"]}）')
        if not s["metrics"]:
            lines.append("- 近7天无店铺快照；销售、转化均未知。")
        for key, v in s["metrics"].items():
            lines.append(f'- {key}（已知合计 / 7日覆盖，未覆盖不计零）')
            for metric, x in v["totals"].items():
                lines.append(f'  - {metric}: {x["known_sum"] if x["days"] else "未知"} ({x["days"]}/7)')
            for currency, amounts in v["money_by_currency"].items():
                for field, data in amounts.items():
                    lines.append(f'  - {field} ({currency} 最小单位): {data["known_sum"] if data["days"] else "未知"} ({data["days"]}/7)')
            ratio = v["paid_orders_per_visit"]
            lines.append(f'  - paid_orders / visits: ' + (f'{ratio:.2%}' if ratio is not None else '未知') +
                         f'（双方都有记录的 {v["paired_days"]} 天；非去重买家转化率）')
            if v["wow_count_change"]:
                lines.append("  - 较前7天变化（仅两周均有7天）："
                             + "，".join(f"{k} {n:+d}" for k, n in v["wow_count_change"].items()))
            if v["wow_orders_per_visit_percentage_points"] is not None:
                lines.append(f'  - 支付单/访问次数较前周 {v["wow_orders_per_visit_percentage_points"]:+.2f} 个百分点')
            for x in v["sources"]:
                lines.append(f'  - {x["day"]} {x["status"]}: {x["source"]}')
        for key, e in s["economics"].items():
            value = e["unit_contribution_minor"]
            lines.append(f'- {key} 单件贡献（{e["basis"]}，{e["currency"]} 最小货币单位）: ' +
                         (str(value) if value is not None else "未知；缺 " + ", ".join(e["missing"])) +
                         f'（{e["as_of"]}，{e["source"]}）')
        for suggested in s["next_checks"]:
            lines.append("- 下一步核验：" + suggested)
        for e in s["experiments"]:
            lines.append(f'- {e["key"]}: {e["decision"]}；{e["reason"]} → {e["next_step"]}（{e["as_of"]}，{e["source"]}）')
            lines.append("  - 依据：" + "；".join(e["evidence"]))
    return "\n".join(lines)
