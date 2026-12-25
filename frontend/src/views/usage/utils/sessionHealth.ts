import type { SessionSample } from '@/api'

const interval = 600_000
type Signal = 'uncached' | 'lowHit' | 'sustained' | 'growth' | 'drop' | 'miss' | 'frequent' | 'weak'
type Turn = SessionSample & { signals: Signal[], hit: number | null, reduction: number | null }

function hitRate(row: SessionSample) {
  return row.input && row.cached !== null && row.cached <= row.input
    ? row.cached / row.input
    : null
}

function summarize(turns: Turn[]) {
  const latest = turns[turns.length - 1]!
  let peak: number | null = null
  let last: number | null = null
  let cached = 0
  let measured = 0
  let compactions = 0
  let uncached = 0
  let lowHit = 0
  let measuredTurns = 0
  const aggregate = !latest.session || latest.subagent
  const costs = new Map<string, number>()
  const signals = new Set<Signal>()
  for (const row of turns) {
    if (row.compact && row.success)
      compactions++
    if (!row.compact && row.success && row.input !== null) {
      last = row.input
      peak = Math.max(peak ?? 0, last)
      if (row.hit !== null) {
        measuredTurns++
        if (aggregate) {
          if (row.input - row.cached! >= 50000) {
            row.signals.push('uncached')
            uncached++
          }
          if (row.input >= 100000 && row.hit < 0.5) {
            row.signals.push('lowHit')
            lowHit++
          }
        }
        measured += row.input
        cached += row.cached!
      }
    }
    for (const signal of row.signals)
      signals.add(signal)
    if (row.signals.length && row.currency && row.cost !== null)
      costs.set(row.currency, (costs.get(row.currency) ?? 0) + Number(row.cost))
  }
  turns.reverse()
  return {
    latest,
    aggregate,
    measuredTurns,
    uncached,
    lowHit,
    peak,
    last,
    hit: measured
      ? cached / measured
      : null,
    compactions,
    costs,
    signals,
    turns,
    flaggedTurns: turns.filter(turn => turn.signals.length),
  }
}

// 按 Key 和真实会话顺序先判断相邻性，再按实际模型和账号分组展示
export function analyzeSessions(samples: SessionSample[]) {
  const groups = new Map<string, Turn[]>()
  const sessions = new Map<string, Turn[]>()
  for (const sample of samples) {
    // 子代理可能共用父会话标识，不能把多个子代理的请求串成同一条时间线
    const bucket = sample.session && !sample.subagent
      ? sessions
      : groups
    const id = JSON.stringify(!sample.session
      ? ['key', sample.keyId]
      : sample.subagent
        ? [
            'agent',
            sample.keyId,
            sample.session,
            sample.provider,
            sample.account,
            sample.model,
          ]
        : [sample.keyId, sample.session])
    const turns = bucket.get(id) ?? []
    turns.push({
      ...sample,
      signals: [],
      hit: hitRate(sample),
      reduction: null,
    })
    bucket.set(id, turns)
  }
  for (const turns of groups.values())
    turns.sort((a, b) => a.started - b.started)
  for (const [id, turns] of sessions) {
    let previous: Turn | undefined
    let beforeCompact: number | null = null
    let busyUntil = 0
    let long = 0
    let misses = 0
    let compacts: number[] = []
    for (const row of turns.sort((a, b) => a.started - b.started)) {
      const group = JSON.stringify([
        id,
        row.provider,
        row.account,
        row.model,
      ])
      const bucket = groups.get(group) ?? []
      bucket.push(row)
      groups.set(group, bucket)
      const linked = previous?.success && previous.ended !== null && row.success && row.account && row.model
        && row.account === previous.account && row.model === previous.model && row.provider === previous.provider
        && row.started >= busyUntil && row.started - previous.ended <= interval
      busyUntil = Math.max(busyUntil, row.ended ?? Number.POSITIVE_INFINITY)
      if (!linked) {
        beforeCompact = null
        compacts = []
      }
      if (row.compact && row.success) {
        compacts = compacts.filter(time => row.started - time <= interval)
        compacts.push(row.started)
        if (compacts.length >= 3)
          row.signals.push('frequent')
        if (linked && previous && !previous.compact)
          beforeCompact = previous.input
      }
      if (linked && previous?.compact && beforeCompact && !row.compact && row.input !== null) {
        row.reduction = 1 - row.input / beforeCompact
        if (row.input > beforeCompact * 0.7)
          row.signals.push('weak')
      }
      if (linked && previous && !previous.compact && !row.compact && previous.input && row.input) {
        long = row.window && row.input >= row.window * 0.95
          ? long + 1
          : 0
        misses = row.hit !== null && row.input - row.cached! >= 50000
          ? misses + 1
          : 0
        if (long >= 3)
          row.signals.push('sustained')
        if (misses >= 3)
          row.signals.push('miss')
        if (row.input - previous.input >= 80000)
          row.signals.push('growth')
        if (row.input >= 100000 && previous.hit !== null && previous.hit >= 0.9 && row.hit !== null && row.hit < 0.5)
          row.signals.push('drop')
      }
      else {
        long = 0
        misses = 0
      }
      previous = row
    }
  }
  const rows = [
    ...groups.values(),
  ].map(summarize).sort((a, b) =>
    Number(Boolean(b.signals.size)) - Number(Boolean(a.signals.size)) || b.latest.started - a.latest.started)
  return {
    rows,
    flagged: rows.filter(row => row.signals.size).length,
  }
}
