import assert from 'node:assert/strict';
import test from 'node:test';
import { app } from '../../_shared/test/harness.mjs';

test('see, score, decide and keep it', async () => {
  const a = await app('product-pick');
  try {
    let s = (await a.get('api/status')).body;
    assert.equal(s.items.length, 7);
    const bag = () => s.items.find(i => i.id === 's7');
    assert.equal(bag().margin.pct, null);
    assert.ok(bag().stops.includes('超重'));
    assert.equal(s.items.find(i => i.id === 's3').scores.demand.value, 4);
    const send = async (command, args) => (await a.post('api/command', { command, args }));

    assert.equal((await send('decide', { ids: [], decision: 'test' })).status, 422);
    assert.equal((await send('decide', { ids: ['s3', 'nope'], decision: 'test' })).status, 422);
    assert.equal((await send('constructor', {})).status, 422);
    assert.equal((await send('settings', { weights: { demand: 90 } })).status, 422);
    assert.equal((await send('add', { name: 'x', source_url: 'javascript:alert(1)' })).status, 422);

    await send('decide', { ids: ['s3', 's6'], decision: 'test', reason: '轻' });
    await send('settings', { fx_php_per_cny: 8, extra_10g_php: 1, fee_pct: 10 });
    await send('update', { id: 's7', scores: { content: 5 } });
    s = (await a.get('api/status')).body;
    assert.equal(s.counts.test, 2);
    assert.equal(s.items.find(i => i.id === 's3').reason, '轻');
    // 298 - 21.1*8 - (8 + 34*1) - 29.8 = 57.4 -> 19.3%
    assert.equal(bag().margin.pct, 19.3);
    assert.ok(bag().stops.includes('毛利不足'));
    assert.deepEqual(bag().scores.content, { value: 5, by: 'me' });

    const added = (await send('add', { name: '手机壳', sales_day: '600', weight_g: '40' })).body;
    assert.equal(added.items.length, 8);
    assert.equal(added.items.find(i => i.id === added.id).scores.fulfilment.value, 5);
  } finally { await a.stop(); a.remove(); }
});
