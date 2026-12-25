import assert from 'node:assert/strict'
// eslint-disable-next-line test/no-import-node-test -- 前端未引入 Vitest，直接用 Node 内置测试运行器
import check from 'node:test'
import { analyzeSessions } from '../src/views/usage/utils/sessionHealth.ts'

function analyze(...overrides) {
  return analyzeSessions(overrides.map((patch, index) => ({
    id: String(index),
    keyId: 'alice',
    session: 'thread',
    model: 'model',
    provider: 'provider',
    account: 'a',
    started: index * 2000,
    ended: index * 2000 + 1000,
    success: true,
    input: 260000,
    cached: 259000,
    window: 272000,
    ...patch,
  })).reverse())
}

check('使用各自模型的窗口，缺少窗口或会话时不推断', () => {
  for (const [window, flagged] of [
    [272000, 1],
    [500000, 0],
    [null, 0],
  ]) {
    const report = analyze(...Array.from({ length: 4 }, () => ({ window })))
    assert.equal(report.flagged, flagged)
  }
  const report = analyze({ session: null }, { session: null })
  assert.equal(report.rows.length, 0)
  assert.equal(report.unknown[0].count, 2)
})

check('跨 Key、模型、账号、重叠、失败、长间隔和压缩后不报缓存骤降', () => {
  for (const patch of [
    { keyId: 'bob' },
    { model: 'other' },
    { account: 'b' },
    { ended: 3000 },
    { success: false },
    { compact: true },
    { cached: null },
  ])
    assert.equal(analyze(patch, { cached: 0 }).flagged, 0)
  assert.equal(analyze({}, { started: 601001, ended: 603000, cached: 0 }).flagged, 0)
  const row = analyze({}, { cached: 0, input: 100000 }).rows[0]
  assert.deepEqual([...row.signals], ['drop'])
  assert.equal(row.hit, 259000 / 360000)
})

check('压缩前后比较和频繁压缩', () => {
  const row = analyze({}, { compact: true }, { input: 240000, cached: 0 }).rows[0]
  assert.deepEqual([...row.signals], ['weak'])
  assert.equal(row.turns[0].reduction, 1 - 240000 / 260000)
  assert.equal(analyze({}, { compact: true }, { input: 50000, cached: 0 }).flagged, 0)
  assert.equal(analyze(...Array.from({ length: 3 }, () => ({ compact: true }))).rows[0].signals.has('frequent'), true)
})

check('增长和连续高未缓存量按请求去重计费', () => {
  const row = analyze({}, { cached: 0 }, { cached: 0 }, {
    input: 350000,
    cached: 0,
    cost: '1.20',
    currency: 'USD',
  }).rows[0]
  assert.equal(row.signals.has('growth'), true)
  assert.equal(row.signals.has('miss'), true)
  assert.equal(row.costs.get('USD'), 1.2)
})
