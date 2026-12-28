# Playbook: TikTok Shop Southeast Asia cross-border store — checked 2026-12-28

One route among several. Use it when the seller holds (or is registering) a mainland or Hong Kong enterprise or a mainland individual-business licence and wants the cheapest way to run the whole loop once: store, product, order, fulfilment, payout, after-sales. Steps, owners and gates are in `playbooks/tiktok-shop-sea.json`; track progress with:

```sh
python3 scripts/playbook.py show tiktok-shop-sea
python3 scripts/playbook.py status tiktok-shop-sea /private/sea-progress.json
```

Progress files are private (outside Git). `status` answers "which step are we on, what blocks it, what is left, which steps wait on the user". It never acts.

## Market choice (compare, don't guess)
Recheck numbers before reuse. Fees from a 2026-11-24 summary of the official rate card; entry rules from the 2026-12-04 official announcement (see `policy-checks.md`).

| Market | Cross-border entry | Language | Platform take (commission + transaction fee) | Typical order value | Main risk |
|---|---|---|---|---|---|
| Philippines | yes | English | 5.0–9.1% + 2.24% (lowest) | low (about US$8–25) | COD refusals and returns; one seller reported ~22% at ~2,000 orders |
| Singapore | yes | English | 5.45–8.18% + 3.27% | high (US$30–80) | small market, slow to reach volume |
| Malaysia | yes | Malay, English, Chinese | 0–21.06% + 3.78% by category | mid | crowded with Chinese sellers; bestseller lists dominated by Malay-language local stores |
| Thailand | yes | Thai required | 6.42–11.77% + 3.21% | low–mid | local-language content, strong local sellers |
| Vietnam | yes | Vietnamese required | ~14% + 6% | low | highest take |
| Indonesia | no (local entity and local warehouse only) | — | — | — | not open to cross-border |

Decision rule used: if the seller can make natural English video and live content, start in the **Philippines** (largest English market, lowest take), open **Singapore** as the second store on the same licence. If they cannot, Malaysia is the usual Chinese-speaking start. Switch rule: after 50 orders, refusal + return above 20% or a negative unit margin opens the second market.

## Product rules for a COD-heavy market
- Packed weight under 100 g, not fragile; no batteries, liquids, powders, cosmetics, supplements, food, baby or children's products, brands.
- One-piece dropship cost around ¥5; price at least 3× cost (about ₱99–299).
- Cost every SKU with refusal at 25%: price − item − platform take − creator commission (10–12% typical) − shipping − refusal loss. Positive before ads, or drop it.
- Data: FastMoss / Kalodata bestseller and new-product lists (guest view shows the top 10), Shopee same-item price, Seller Center opportunity products after approval, Xiaohongshu seller notes via `webhelm platform run xhs research` (treat promotional notes skeptically).

## Fulfilment and account health (from the platform rules)
- Pack within 48 h of payment; scanned at the platform warehouse or picked up within 3 calendar days; late-dispatch rate under 4%.
- Fake fulfilment (empty parcels, invalid or recycled tracking, tracking before the goods exist) can freeze funds for 90–180 days. Dropship only when each order has a dispatch record.
- Labels and parcels carry no other-platform links, QR codes or flyers.
- Shops under one licence are linked: a risk-control action on one can affect the others.

## Communication map
| Party | Channel | Tool | Rule |
|---|---|---|---|
| Supplier | 1688 Wangwang, then WeChat once offered | WebHelm, WeChat Bro | user approves each outbound batch |
| Registrar, bank | WeChat | WeChat Bro | ask about in-person signing and address acceptance before paying |
| Buyer | TikTok Shop chat only, market language | iPhone Helm, WebHelm | no off-platform contacts; bots labelled automated; human reply within 24 h |
| Creators | Seller Center affiliate tools | WebHelm | use built-in invitations, no mass bots; samples cost money |

## Automation boundary
The platform forbids unauthorised third-party tools that access TikTok Shop, engagement manipulation and fake accounts. Prefer authorised ERP integrations for listing and order sync; use WebHelm for research, form preparation and reading the seller's own data; post videos from Seller Center (front-end posts may not reach the target country).

## Private seller profile
Keep reusable non-secret onboarding data in a private 0600 file outside Git (company names, contact phone/email, store names, return address, bank and branch name, document paths). Fill forms from it with a local helper that prints only field status. Never store ID, bank-account, credit-code, password or one-time-code values there; WebHelm `secure_fill` handles only one-time password/OTP fields. ID entry, face check, agreements, payment and the final create/submit press stay with the account holder.
