import assert from 'node:assert/strict'
// eslint-disable-next-line test/no-import-node-test -- 前端未引入 Vitest，直接用 Node 内置测试运行器
import check from 'node:test'
import { analyzeKeys, analyzeSessions } from '../src/views/usage/utils/sessionHealth.ts'

function samples(...overrides) {
  return overrides.map((patch, index) => ({
    id: String(index),
    keyId: 'alice',
    session: 'thread',
    subagent: false,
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
  })).reverse()
}

function analyze(...overrides) {
  return analyzeSessions(samples(...overrides))
}

function keys(...overrides) {
  return analyzeKeys(samples(...overrides))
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
  assert.equal(report.rows.length, 1)
  assert.equal(report.rows[0].turns.length, 2)
  assert.equal(report.flagged, 0)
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

check('缺少会话时按 Key 加权，独立统计高未缓存量和大输入低命中，费用去重', () => {
  const batch = [
    { input: 50000, cached: 0 },
    { input: 100000, cached: 50000, model: 'other' },
    {
      input: 100000,
      cached: 49999,
      cost: '0.2',
      currency: 'USD',
    },
    { input: 200000, cached: null },
    { input: 200000, cached: 0, success: false },
    { input: 200000, cached: 0, compact: true },
    { input: 200000, cached: 200000, keyId: 'bob' },
  ]
  const report = analyze(...batch.map(row => ({ ...row, session: null })), {})
  assert.equal(report.rows.length, 3)
  assert.equal(report.flagged, 1)
  const row = report.rows[0]
  assert.equal(row.aggregate, true)
  assert.equal(row.measuredTurns, 3)
  assert.equal(row.hit, 99999 / 250000)
  assert.equal(row.lowHit, 1)
  assert.equal(row.uncached, 3)
  assert.deepEqual(row.flaggedTurns.map(turn => turn.id), ['2', '1', '0'])
  assert.deepEqual([...row.signals], ['uncached', 'lowHit'])
  assert.equal(row.costs.get('USD'), 0.2)
})

check('主线程和子代理交替时不误报突增，主线程仍能发现真实骤降', () => {
  const report = analyze(
    { input: 155000, cached: 154000 },
    { input: 33003, cached: 30263, subagent: true },
    { input: 155848, cached: 155559 },
    { input: 37622, cached: 35362, subagent: true },
    { input: 160000, cached: 0 },
  )
  assert.equal(report.rows.length, 2)
  assert.deepEqual([...report.rows[0].signals], ['drop'])
  assert.equal(report.rows[1].signals.size, 0)
  assert.equal(report.rows[1].latest.subagent, true)
})

check('共用父标识的子代理不做跨轮比较，主线程压缩不受子代理干扰', () => {
  const report = analyze({}, { compact: true }, { subagent: true, input: 10000, cached: 9900 }, { subagent: true, input: 250000, cached: 0 }, { input: 50000, cached: 0 })
  const agent = report.rows.find(row => row.latest.subagent)
  const main = report.rows.find(row => !row.latest.subagent)
  assert.deepEqual([...agent.signals], ['uncached', 'lowHit'])
  assert.equal(main.turns[0].reduction, 1 - 50000 / 260000)
  assert.equal(main.signals.size, 0)
})

check('Key 汇总只提示反复出现的问题，忽略新会话、单次波动、长间隔和正常压缩', () => {
  const miss = { input: 120000, cached: 0 }
  const hit = { input: 120000, cached: 119000 }
  assert.equal(keys(miss, hit, miss, hit).flagged, 0)
  assert.equal(keys(hit, miss, hit, { ...miss, started: 700000 }).flagged, 0)
  assert.equal(keys(hit, miss, { compact: true }, miss, hit, miss).flagged, 0)
  assert.equal(keys(hit, miss, hit, { ...miss, session: 'other' }).flagged, 0)
  const row = keys(hit, miss, hit, miss, hit, { session: 'other' }).rows[0]
  assert.equal(row.severity, 2)
  assert.equal(row.lastIssue, 6000)
  assert.equal(row.turns.length, 6)
  assert.equal(row.flaggedTurns.length, 2)
  assert.equal(row.uncached, 240000)
})

check('多会话按 Key 合并，多种异常按请求去重，已知费用按币种分开统计', () => {
  const miss = {
    input: 245000,
    threshold: 244800,
    cached: 0,
    cost: '1',
    currency: 'USD',
  }
  const result = keys({}, miss, miss, { ...miss, currency: 'EUR' }, { session: 'other' }, { keyId: 'bob' })
  assert.equal(result.rows.length, 2)
  assert.equal(result.flagged, 1)
  const row = result.rows[0]
  assert.equal(row.latest.keyId, 'alice')
  assert.deepEqual([...row.issues].sort(), ['cache', 'context'])
  assert.equal(row.flaggedTurns.length, 3)
  assert.equal(row.uncached, 735000)
  assert.equal(row.costs.get('USD'), 2)
  assert.equal(row.costs.get('EUR'), 1)
})

check('压缩效果偶尔不佳不提醒，反复降幅小时提醒', () => {
  const compact = { compact: true }
  assert.equal(keys({}, compact, {}).flagged, 0)
  assert.equal(keys({}, compact, {}, compact, { input: 50000 }).flagged, 0)
  assert.deepEqual([
    ...keys({}, compact, {}, compact, {}).rows[0].issues,
  ], ['compression'])
})

check('无标识和子代理仅提示集中低命中待核实，不跨模型、账号或类型拼接', () => {
  const miss = { session: null, cached: 0 }
  for (const patch of [
    { model: 'm' },
    { account: 'b' },
    { subagent: true },
    { started: 601000 },
    { cached: null },
    { success: false },
  ]) {
    assert.equal(keys(miss, miss, {
      ...miss,
      ...patch,
    }).flagged, 0)
  }
  const report = keys(miss, miss, miss, { session: 'known' })
  assert.equal(report.identified, 1)
  assert.equal(report.total, 4)
  const row = report.rows[0]
  assert.equal(row.severity, 1)
  assert.deepEqual([...row.issues], ['unverified'])
})
