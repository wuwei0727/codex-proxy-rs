import type { RequestOptions } from '../request'
import type { AnalyticsMetadata } from '../types/analytics'
import type { DashboardHealthTimeline } from './dashboard'
import type { UsageBilling, UsageLatencyDetails, UsageTokenDetails } from './usage'
import request from '../request'

export interface KeyUsageConfig {
  name: string
  plaintextKey: string
}

export interface KeyUsageMetrics {
  requests: number
  inputTokens: number
  outputTokens: number
  cachedInputTokens: number
  cacheWriteInputTokens: number
  reasoningOutputTokens: number
  totalTokens: number
  costUsd: string | null
  costIncomplete: boolean
}

export interface KeyUsageBudget {
  name: string
  prefix: string
  maxConcurrency: number
  requestsPerMinute: number
  dailyLimitUsd: string
  dailyUsedUsd: string
  dailyResetsAt: string | null
  dailyResetsAtDisplay: string | null
  weeklyLimitUsd: string
  weeklyUsedUsd: string
  weeklyResetsAt: string | null
  weeklyResetsAtDisplay: string | null
}

export interface KeyUsageTrendPoint extends KeyUsageMetrics {
  time: string
  bucketSeconds: number
  label: string
}

export interface KeyUsageOverview {
  analytics: AnalyticsMetadata
  asOf: string
  asOfDisplay: string
  startTime: string
  endTime: string
  key: KeyUsageBudget
  summary: KeyUsageMetrics
  trend: KeyUsageTrendPoint[]
  healthTimeline: DashboardHealthTimeline
}

export type KeyUsageRecordKind = 'success' | 'error' | 'all'

export interface KeyUsageRecord {
  id: string
  createdAt: string
  createdAtDisplay: string
  model: string | null
  route: string | null
  reasoningEffort: string | null
  reasoningPreset: string | null
  clientTransport: string | null
  upstreamTransport: string | null
  tokenDetails: UsageTokenDetails | null
  billing: UsageBilling | null
  latencyMs: number | null
  firstTokenLatencyMs: number | null
  latencyDetails: Pick<UsageLatencyDetails, 'firstEventMs' | 'firstReasoningMs' | 'firstTextMs'>
  clientIp: string | null
  userAgent: string | null
  status: 'success' | 'error' | 'incomplete' | 'cancelled' | 'running' | 'unknown'
  statusCode: number | null
}

export interface KeyUsagePage {
  items: KeyUsageRecord[]
  currentPage: number
  pageSize: number
  total: number
}

export interface KeyUsageQuery {
  period?: 'today' | '7d' | '30d'
  asOf?: number
  startTime?: string
  endTime?: string
  model?: string
}

interface KeyUsageRecordsQuery extends KeyUsageQuery {
  kind: KeyUsageRecordKind
  currentPage: number
  pageSize: number
}

export function getKeyUsageOverview(data: KeyUsageQuery, options: RequestOptions = {}) {
  return request<KeyUsageOverview>({
    url: '/api/key-usage/overview',
    method: 'GET',
    params: data,
    ...options,
  })
}

export function getKeyUsageConfig(options: RequestOptions = {}) {
  return request<KeyUsageConfig>({
    url: '/api/key-usage/config',
    method: 'GET',
    ...options,
  })
}

export function getKeyUsageRecords(data: KeyUsageRecordsQuery, options: RequestOptions = {}) {
  return request<KeyUsagePage>({
    url: '/api/key-usage/records',
    method: 'GET',
    params: data,
    ...options,
  })
}

// 查询合同共用管理统计的响应类型，身份范围由 Key 专用端点固定
export const keyUsageAnalytics = {
  summary: (params: KeyUsageQuery, options: RequestOptions = {}) => request<import('./usage').UsageSummaryResponse>({
    url: '/api/key-usage/summary',
    method: 'GET',
    params,
    ...options,
  }),
  health: (params: KeyUsageQuery, options: RequestOptions = {}) => request<import('./usage').UsageMetricResponse<'health'>>({
    url: '/api/key-usage/metric',
    method: 'GET',
    params: { ...params, metric: 'health' },
    ...options,
  }),
  performance: <M extends import('./usage').UsagePerformanceMetric>(params: KeyUsageQuery & { metric: M }, options: RequestOptions = {}) => request<import('./usage').UsageMetricResponse<M>>({
    url: '/api/key-usage/metric',
    method: 'GET',
    params,
    ...options,
  }),
  cost: <M extends import('./usage').UsageCostMetric>(params: KeyUsageQuery & { metric: M }, options: RequestOptions = {}) => request<import('./usage').UsageMetricResponse<M>>({
    url: '/api/key-usage/metric',
    method: 'GET',
    params,
    ...options,
  }),
  diagnostics: (params: KeyUsageQuery & { dimension: string }, options: RequestOptions = {}) => request<import('./usage').UsageDiagnosticsResponse>({
    url: '/api/key-usage/diagnostics',
    method: 'GET',
    params,
    ...options,
  }),
}
