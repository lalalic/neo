# Company and vendor

Goal: a legal licence for someone with no office, at a known total cost, through a vendor the next user can reuse.

## What to buy
Default to a **full-service package**: company registration + recognised hosted address + bookkeeping. An address alone is rarely sold separately, and a company must keep books and file taxes even with no sales, so bookkeeping is a real cost, not automatically a trick. Judge the total, not the headline.

- Taobao prices of CNY 5–100 are deposits or placeholders. Never report one as the price.
- One published Guangzhou guide (2026, https://www.sohu.com/a/1069406351_122901265) lists CNY 500–1,500 agency fee, 2,000–6,000/year address, 200–400/month small-taxpayer bookkeeping. It is a single commercial source and cities vary; use it only to spot quotes that are too good. Free or cheap addresses exist in some parks, so ask, but do not promise CNY 300/year.
- Subscribed capital must generally be paid within five years (https://www.samr.gov.cn/zw/zfxxgk/fdzdgknr/xwxcs/art/2023/art_4d25423ee4ec4da988871decf43a7db6.html). Choose an amount the user can really pay.
- An address that cannot receive mail or pass a check can put the company on the abnormal-operations list (经营异常名录).

## Statuses
`candidate` (public listing) → `contact_attempted` → `contacted` → `reply_available` → `quoted` (itemised, in writing) → `qualified` (gate passed) → `contracted` → `registered` (licence verified officially). `declined` is final: never contact again.

## Contact on Taobao
The ledger is private (directory 0700, file 0600). Default: `~/.neo/data/app/ecommerce-partners/inquiries.json`; use `--ledger` for another file in that directory. Check existing ledgers there first so no shop is asked twice.

```sh
python3 scripts/taobao-partner.py inquire --profile PROFILE --shop 'EXACT SHOP NAME' \
  --item-url 'https://detail.tmall.com/item.htm?id=ID' --message-file /private/inquiry.txt \
  --allow-contact --approval-reference REF
python3 scripts/taobao-partner.py inspect --profile PROFILE
python3 scripts/taobao-partner.py follow-up --profile PROFILE --shop 'EXACT SHOP NAME' \
  --message-file /private/followup.txt --allow-contact --approval-reference REF
python3 scripts/taobao-partner.py mark --shop 'EXACT SHOP NAME' --status quoted --wechat-name '微信备注名'
```
The script writes a fence before clicking send, so a crash leaves `contact_attempted`; run `inspect` to reconcile, never resend. If it reports `needs_user`, Taobao is restricting product pages and lifts that itself after a while: stop, do not reload or switch route. Read replies yourself: "有的" is not a quote. One follow-up per unanswered message; after two silent business days, move on.

Inquiry template (short messages get answered). Say nothing about the user: no name, ID type, residence or address. If a vendor needs such a detail to quote, ask the user first:
> 您好，想注册一人有限公司做跨境电商（TikTok Shop），没有自己的注册地址。请问：1）能提供可用的注册地址吗，哪个城市？2）注册+地址+记账，第一年和第二年各一共多少钱？3）法人能全程线上办、不到场吗？4）对公账户能协助开吗，法人要不要到场？先咨询，合适就下单，谢谢！

Follow up only on what the gate still lists as missing. If the user wants a long-term supply for many customers, say so honestly but never promise volume.

## Move to WeChat
1. Get the contact from the verified Taobao chat, never from a stranger who writes first. Some shops refuse; staying on Taobao is fine.
2. WeChat Bro cannot add friends. The user scans or adds the vendor and sets a unique remark name such as `注册-店名`.
3. `npx wechat-bro get-contact --name '注册-店名'` must match exactly one contact; then `send-text --to --content` with approved text. Ask which account when there are several (`--profile`).
4. For day-to-day progress chat, and only if the user agrees, `watch '注册-店名' --mode maintainer` with this in that contact's `rules.md`:
   > 只聊公司注册进度、材料清单和报价。付款、改价、签约、发送证件或验证码一律先请示我。不承诺订单量。
5. WeChat Bro raises no event for received files, so ask the user to check the phone when a contract or licence is sent.
WeChat is for documents and progress. Keep the order and payment on Taobao for buyer protection. The user sends their own ID, only after ordering, watermarked "仅用于办理XX公司注册".

## Score the quote
```sh
python3 scripts/vendor-gate.py /private/offer.json --budget-cny FIRST_YEAR --renewal-budget-cny LATER_YEARS --require-payout-route
```
Totals must include every mandatory fee: agency, address, bookkeeping, seal, tax device, deposit. Each true gate needs its `_evidence`. Add `--mode address_only` when the user files and keeps books themselves. `qualified` means the evidence is complete; it is not permission to pay.

Check independently:
- Vendor's company on gsxt.gov.cn, and its 代理记账许可证 if it sells bookkeeping.
- Exact address and proof the registrar accepts it for this activity; who receives mail and handles inspections.
- Renewal price, exit, address change and closure (注销) fees, refund if registration is refused.
- **Bank:** named bank and branch, whether the legal representative must appear in person, documents, fees. This is the most common trap for someone overseas. If nobody can confirm it, do not register yet; compare the Hong Kong route in `policy-checks.md`.

## If every vendor fails
Try parks and official online registration in `vendor-leads.md`, then another city, then Hong Kong. Keep the product track moving.

## Human steps in the browser
When the user must log in or type personal data, use WebHelm Design Mode or secure input per the `webhelm` Skill, keep that Session alive, and continue other read-only work. Resume only after reading the live state. Use `iphone-helm` only for approved phone-only identity steps; the face check is always the user's own.
