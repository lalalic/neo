# 选品台

Picture cards for product candidates: what a test batch costs, what each unit would earn, the listing and
supplier pages to verify, and a decision (test / backup / drop).

- Profit formula and every global number with its source and trust level: `server/strategy.mjs`.
- `server/seed.mjs`: dated observations from FastMoss, 1688 and Yiwugo.
- Pictures: the page CSP allows none from outside, so `server/images.mjs` fetches only those the data names,
  from three fixed hosts, into memory.
- The extra-weight shipping price is a third-party estimate until confirmed in Seller Center; the page says so.
- WebMCP tools: `product_pick_status`, `_add`, `_update`, `_decide`, `_settings`.

Test: `node --test apps/product-pick/test/*.test.mjs`
