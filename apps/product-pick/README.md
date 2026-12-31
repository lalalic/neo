# 选品台

One page to see product candidates, scored by our selection strategy, and decide test / backup / drop.

- Strategy and margin formula: `server/strategy.mjs`. Weights, thresholds and cost inputs are editable on the page.
- `server/seed.mjs` holds dated real observations; blank values stay blank, so margin is not guessed.
- WebMCP tools: `product_pick_status`, `_add`, `_update`, `_decide`, `_settings`. In a background tab a call may wait until the page renders a frame.
- Data: `state.json` in the app data folder.

Test: `node --test apps/product-pick/test/*.test.mjs`
