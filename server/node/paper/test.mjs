/* Engine checks. Run: node server/node/paper/test.mjs */

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import assert from 'node:assert/strict';
import {createPaper} from './engine.mjs';

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'markt-paper-test-'));
const dbPath = path.join(dir, 'paper.db');
const SYM = 'upstox:NSE_EQ|INE002A01018';
let clock = Date.parse('2026-12-02T10:00:00+05:30');
let price = 1000;
const quotes = () => [{id: SYM, price, change: 0, changePct: 0, high: price, low: price, prevClose: 1000, at: clock}];

const paper = createPaper({
  dbPath,
  quoteSource: async (ids) => ids.includes(SYM) ? quotes() : [],
  now: () => clock,
  capital: 100_000,
  leverage: 5,
  slippageBps: 0,
});

const near = (a, b, eps = 0.02) => assert.ok(Math.abs(a - b) <= eps, `${a} != ${b}`);
const meta = {symbolId: SYM, ticker: 'RELIANCE', name: 'Reliance Industries', exchange: 'NSE'};

// 1. Market buy opens an MIS position and blocks margin.
let out = await paper.placeOrder({...meta, side: 'BUY', qty: 10, type: 'MARKET', product: 'MIS'});
assert.equal(out.order.status, 'FILLED');
assert.equal(out.paper.account.positions.length, 1);
assert.equal(out.paper.account.positions[0].qty, 10);
near(out.paper.account.positions[0].avg, 1000);
near(out.paper.account.marginUsed, 2000);
near(out.paper.account.available, out.paper.account.cash - 2000);

// 2. Mark to market.
price = 1010;
clock += 2000;
out = await paper.snapshot();
near(out.account.unrealized, 100);
near(out.account.equity, out.account.cash + 100);

// 3. Close and realize.
out = await paper.placeOrder({...meta, side: 'SELL', qty: 10, type: 'MARKET', product: 'MIS'});
assert.equal(out.paper.account.positions.length, 0);
assert.equal(out.paper.account.marginUsed, 0);
near(out.paper.trades.find((t) => t.side === 'SELL').realized, 100);

// 4. Limit order rests, then fills when crossed.
price = 1000;
out = await paper.placeOrder({...meta, side: 'BUY', qty: 5, type: 'LIMIT', price: 990, product: 'MIS'});
assert.equal(out.order.status, 'OPEN');
price = 989;
clock += 2000;
await paper.tick();
assert.equal(paper.store.order(out.order.id).status, 'FILLED');
assert.equal(paper.store.position(SYM).qty, 5);

// 5. Cancel a resting order.
price = 1000;
clock += 2000;
out = await paper.placeOrder({...meta, side: 'BUY', qty: 5, type: 'LIMIT', price: 900, product: 'MIS'});
assert.equal(out.order.status, 'OPEN');
out = await paper.cancelOrder(out.order.id);
assert.equal(out.order.status, 'CANCELLED');

// 6. CNC delivery buy and sell.
out = await paper.placeOrder({...meta, side: 'BUY', qty: 3, type: 'MARKET', product: 'CNC'});
assert.equal(out.paper.account.holdings.length, 1);
assert.equal(out.paper.account.holdings[0].qty, 3);
const cashAfterBuy = out.paper.account.cash;
price = 1020;
out = await paper.placeOrder({...meta, side: 'SELL', qty: 3, type: 'MARKET', product: 'CNC'});
assert.equal(out.paper.account.holdings.length, 0);
assert.ok(out.paper.account.cash > cashAfterBuy, 'delivery proceeds should credit cash');
assert.equal(out.paper.trades.find((t) => t.product === 'CNC' && t.side === 'SELL').realized, 60);

// 7. Insufficient funds is rejected.
out = await paper.placeOrder({...meta, side: 'BUY', qty: 100_000, type: 'MARKET', product: 'MIS'});
assert.equal(out.error, 'order_rejected');
assert.match(out.message, /Insufficient funds/);

// 8. Index and F&O are refused.
out = await paper.placeOrder({symbolId: 'upstox:NSE_INDEX|Nifty 50', side: 'BUY', qty: 1, type: 'MARKET', product: 'MIS'});
assert.equal(out.error, 'order_rejected');
assert.match(out.message, /cash equity only/);

// 9. 15:15 square-off closes MIS positions.
price = 1005;
clock = Date.parse('2026-12-02T15:20:00+05:30');
await paper.tick();
assert.equal(paper.store.positions().length, 0);
assert.ok(paper.store.trades({day: '2026-12-02'}).some((t) => String(t.note ?? '').includes('square-off')));

// 10. State survives a restart.
paper.close();
const reopened = createPaper({dbPath, quoteSource: async () => quotes(), now: () => clock, capital: 100_000, slippageBps: 0});
const boot = await reopened.snapshot();
assert.ok(boot.account.cash > 0);
assert.ok(boot.trades.length >= 4);
reopened.close();

console.log('paper engine: 10 checks passed');
fs.rmSync(dir, {recursive: true, force: true});
