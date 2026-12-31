import assert from 'node:assert/strict';
import test from 'node:test';
import { app } from '../../_shared/test/harness.mjs';

test('money, decisions, settings and picture limits', async () => {
  const a = await app('product-pick');
  try {
    let s = (await a.get('api/status')).body;
    assert.equal(s.items.length, 4);
    const lashes = () => s.items.find(i => i.id === 's6');
    // By hand: 119.2 - 6.89*9.615 - 8*9.615/20 - (8+5*4.5) - 119.2*9.1% - (119.2+36)*2.24% - 5 - 119.2*5% = -6.7
    assert.equal(lashes().money.profit_php, -6.7);
    assert.equal(lashes().money.invest_cny, 145.8);
    assert.equal(lashes().money.lines.reduce((n, [, v]) => n + v, 0).toFixed(0), '-7');
    assert.ok(lashes().stops.includes('亏钱'));
    // By hand: 1200 x 1.65 + 8 = 1988; 119.2 - 15.87 - 0.06 - 30.5 - 10.85 - 3.48 - 5 - 5.96 = 47.5
    assert.deepEqual([lashes().offers[1].qty, lashes().offers[1].invest_cny, lashes().offers[1].profit_php], [1200, 1988, 47.5]);
    const send = (command, args) => a.post('api/command', { command, args });

    // The price it says we need really gives the minimum margin.
    await send('update', { id: 's6', price_php: lashes().money.price_needed_php });
    s = (await a.get('api/status')).body;
    assert.ok(lashes().money.margin_pct >= 30);
    await send('settings', { extra_10g_php: 2, test_qty: 10 });
    await send('decide', { ids: ['s6'], decision: 'test', reason: '轻' });
    s = (await a.get('api/status')).body;
    assert.equal(s.invest_test_cny, 76.9);
    assert.equal(s.params.find(p => p.key === 'extra_10g_php').changed, true);

    assert.equal((await send('settings', { test_qty: 0 })).status, 422);
    assert.equal((await send('decide', { ids: [], decision: 'test' })).status, 422);
    assert.equal((await send('constructor', {})).status, 422);
    assert.equal((await send('add', { name: 'x', demand_url: 'javascript:alert(1)' })).status, 422);
    assert.equal((await send('add', { name: 'x', image_url: 'https://127.0.0.1/a.png' })).status, 422);
    assert.equal((await a.post('api/image', { id: 'nope', n: '0' })).status, 422);
  } finally { await a.stop(); a.remove(); }
});
