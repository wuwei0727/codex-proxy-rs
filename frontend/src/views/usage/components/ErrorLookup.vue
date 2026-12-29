<script setup lang="ts">
import type { OperationError, OperationErrorOrigin } from '@/api'
import type { UsageTimeRangeParams } from '@/composables/useUsageTimeRange'
import { ZPagination, ZSelect } from '@codex-proxy/ui'
import { ChevronDown } from '@lucide/vue'
import { computed, onMounted, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { getOperationErrors } from '@/api'
import { isInternalCall, usageClientIp } from '@/components/usage-records-table/presenter'
import UsageTimeCell from '@/components/usage-records-table/UsageTimeCell.vue'
import { useAccountDisplayMode } from '@/composables/useAccountDisplayMode'
import { useStablePagedQuery } from '@/composables/useStablePagedQuery'
import { formatDuration } from '@/utils/format'
import { maskAccountText } from '@/utils/mask'

const props = defineProps<{ range: () => UsageTimeRangeParams, keyword: string }>()
const { t } = useI18n({ useScope: 'global' })
const { isFull } = useAccountDisplayMode()
const origin = shallowRef<OperationErrorOrigin>()
const origins = computed(() => [
  {
    value: 'external',
    label: t('usage.lookup.external'),
  },
  {
    value: 'invalidKey',
    label: t('usage.lookup.invalidKey'),
  },
  {
    value: 'internal',
    label: t('usage.lookup.internal'),
  },
  {
    value: 'system',
    label: t('usage.lookup.system'),
  },
])
let query: UsageTimeRangeParams & { search?: string, origin?: OperationErrorOrigin }
const { loading, error, items, execute, reloadFromStart, currentPage, pageSize, total } = useStablePagedQuery({
  tableId: 'usage-error-lookup',
  initialPageSize: 10,
  load: (page, options) => getOperationErrors({
    ...query,
    ...page,
  }, options),
})

function isBillingSync(row: OperationError) {
  return row.kind === 'provider' && row.operation === 'platform_billing_sync'
}

function isHealth(row: OperationError) {
  return row.kind === 'health' && row.operation === 'check'
}

function localTime(value: unknown) {
  return typeof value === 'string' && Number.isFinite(Date.parse(value))
    ? new Date(value).toLocaleString()
    : null
}

function retryStopReason(reason: string | null) {
  switch (reason) {
    case 'external_effect': return t('usage.lookup.reasons.external_effect')
    case 'delivery_started': return t('usage.lookup.reasons.delivery_started')
    case 'send_ambiguous': return t('usage.lookup.reasons.send_ambiguous')
    case 'retry_prohibited': return t('usage.lookup.reasons.retry_prohibited')
    case 'replay_not_proven': return t('usage.lookup.reasons.replay_not_proven')
    case 'policy_blocked': return t('usage.lookup.reasons.policy_blocked')
    case 'retry_after_exceeded': return t('usage.lookup.reasons.retry_after_exceeded')
    case 'client_retry_suppressed': return t('usage.lookup.reasons.client_retry_suppressed')
    case 'connection_budget_exhausted': return t('usage.lookup.reasons.connection_budget_exhausted')
    case 'attempt_budget_exhausted': return t('usage.lookup.reasons.attempt_budget_exhausted')
    case 'transient_budget_exhausted': return t('usage.lookup.reasons.transient_budget_exhausted')
    case 'policy_not_eligible': return t('usage.lookup.reasons.policy_not_eligible')
    default: return reason
  }
}

function invalidStage(stage?: string | null) {
  switch (stage) {
    case 'local': return t('usage.lookup.localValidation')
    case 'upstream': return t('usage.lookup.upstreamValidation')
    case 'stream': return t('usage.lookup.streamDelivery')
    default: return null
  }
}

function selectionLabel(code: string) {
  switch (code) {
    case 'missing_authorization': return t('usage.lookup.selection.missing_authorization')
    case 'malformed_authorization': return t('usage.lookup.selection.malformed_authorization')
    case 'unknown_endpoint': return t('usage.lookup.selection.unknown_endpoint')
    case 'method_not_allowed': return t('usage.lookup.selection.method_not_allowed')
    case 'runtime_unavailable': return t('usage.lookup.selection.runtime_unavailable')
    case 'auth_provider_unavailable': return t('usage.lookup.selection.auth_provider_unavailable')
    case 'concurrency_queue_timeout': return t('usage.lookup.selection.concurrency_queue_timeout')
    case 'bound_account_queue_timeout': return t('usage.lookup.selection.bound_account_queue_timeout')
    case 'quota_revision_conflict': return t('usage.lookup.selection.quota_revision_conflict')
    case 'redis_session_timeout': return t('usage.lookup.selection.redis_session_timeout')
    case 'redis_cooldown_timeout': return t('usage.lookup.selection.redis_cooldown_timeout')
    case 'budget_admission_timeout': return t('usage.lookup.selection.budget_admission_timeout')
    case 'budget_admission_unavailable': return t('usage.lookup.selection.budget_admission_unavailable')
    case 'process_interrupted': return t('usage.lookup.selection.process_interrupted')
    case 'recovery_lease_missing': return t('usage.lookup.selection.recovery_lease_missing')
    case 'recovery_lease_expired': return t('usage.lookup.selection.recovery_lease_expired')
    case 'key_rate_limited': return t('usage.lookup.selection.key_rate_limited')
    case 'key_concurrency_limited': return t('usage.lookup.selection.key_concurrency_limited')
    case 'key_limit_unspecified': return t('usage.lookup.selection.key_limit_unspecified')
    case 'account_pool_quota_exhausted': return t('usage.lookup.selection.account_pool_quota_exhausted')
    case 'rate_limited': return t('usage.lookup.selection.rate_limited')
    case 'turn_rate_limit_exceeded': return t('usage.lookup.selection.turn_rate_limit_exceeded')
    case 'tool_rate_limit_exceeded': return t('usage.lookup.selection.tool_rate_limit_exceeded')
    case 'no_available_provider': return t('usage.lookup.selection.no_available_provider')
    case 'no_eligible_account': return t('usage.lookup.selection.no_eligible_account')
    case 'account_scope_empty': return t('usage.lookup.selection.account_scope_empty')
    case 'admission_unavailable': return t('usage.lookup.selection.admission_unavailable')
    case 'redis_admission_timeout': return t('usage.lookup.selection.redis_admission_timeout')
    case 'redis_admission_failed': return t('usage.lookup.selection.redis_admission_failed')
    case 'redis_ping_failed': return t('usage.lookup.selection.redis_ping_failed')
    case 'redis_latency_high': return t('usage.lookup.selection.redis_latency_high')
    case 'redis_aof_delayed_fsync': return t('usage.lookup.selection.redis_aof_delayed_fsync')
    case 'not_attempted': return t('usage.lookup.selection.not_attempted')
    case 'failed': return t('usage.lookup.selection.failed')
    case 'timeout': return t('usage.lookup.selection.timeout')
    case 'confirmed': return t('usage.lookup.selection.confirmed')
    case 'unconfirmed': return t('usage.lookup.selection.unconfirmed')
    case 'disabled': return t('usage.lookup.selection.disabled')
    case 'outside_scope': return t('usage.lookup.selection.outside_scope')
    case 'model_access': return t('usage.lookup.selection.model_access')
    case 'model_mismatch': return t('usage.lookup.selection.model_mismatch')
    case 'catalog': return t('usage.lookup.selection.catalog')
    case 'adapter': return t('usage.lookup.selection.adapter')
    case 'route': return t('usage.lookup.selection.route')
    case 'protocol': return t('usage.lookup.selection.protocol')
    case 'websocket': return t('usage.lookup.selection.websocket')
    case 'credential': return t('usage.lookup.selection.credential')
    case 'not_loaded': return t('usage.lookup.selection.not_loaded')
    case 'shift': return t('usage.lookup.selection.shift')
    case 'cooldown': return t('usage.lookup.selection.cooldown')
    case 'quota_exhausted': return t('usage.lookup.selection.quota_exhausted')
    case 'quota_paused': return t('usage.lookup.selection.quota_paused')
    case 'error': return t('usage.lookup.selection.error')
    case 'excluded': return t('usage.lookup.selection.excluded')
    case 'concurrency': return t('usage.lookup.selection.concurrency')
    case 'weight': return t('usage.lookup.selection.weight')
    default: return code
  }
}

function selectionSummary(row: OperationError) {
  const monitor = row.operation === 'redis_monitor'
  const admission = row.operation === 'reject' && [
    'admission_unavailable',
    'key_limit_unspecified',
    'key_rate_limited',
    'key_concurrency_limited',
  ].includes(row.failureClass)
  const ingress = row.kind === 'api' && row.operation === 'http_ingress' && [
    'missing_authorization',
    'malformed_authorization',
    'method_not_allowed',
    'unknown_endpoint',
    'runtime_unavailable',
    'auth_provider_unavailable',
  ].includes(row.failureClass)
  const admin = row.kind === 'admin' && row.operation === 'http_request'
  const budgetCheck = row.operation === 'reject' && row.providerErrorCode === 'key_budget_unavailable'
  const provider = [
    'concurrency_queue_timeout',
    'process_interrupted',
    'no_available_provider',
    'account_pool_quota_exhausted',
    'quota_exhausted',
    'rate_limited',
  ].includes(row.failureClass)
  if (!monitor && !provider && !admission && !ingress && !admin && !budgetCheck)
    return null
  try {
    const data = JSON.parse(row.message)
    if (admin && !['quota_revision_conflict', 'redis_session_timeout', 'redis_cooldown_timeout'].includes(data?.reason))
      return null
    const filter = data?.filter
    const removed = filter?.removed ?? { model_access: data?.accessRejected, catalog: data?.catalogRejected }
    const counts = (values: Record<string, unknown> | undefined) => Object.entries(values ?? {})
      .filter(([, count]) => typeof count === 'number' && count > 0)
      .map(([key, count]) => `${selectionLabel(key)} × ${count}`)
      .join(' · ')
    const number = (value: unknown) => typeof value === 'number'
      ? value
      : null
    return {
      code: typeof data?.reason === 'string'
        ? data.reason
        : row.failureClass,
      message: typeof data?.message === 'string'
        ? data.message
        : null,
      groups: isFull.value && Array.isArray(data?.groups)
        ? data.groups.filter((name: unknown) => typeof name === 'string').join(' · ')
        : null,
      leaseExpiredAt: localTime(data?.leaseExpiredAt),
      recoveryLagMs: number(data?.recoveryLagMs),
      committed: typeof data?.downstreamCommitted === 'boolean'
        ? data.downstreamCommitted
        : null,
      admission: number(data?.admissionMs),
      waitMs: number(data?.retryAfterMs),
      usage: typeof data?.limitUsed === 'number' && typeof data?.limitMax === 'number'
        ? `${data.limitUsed} / ${data.limitMax}`
        : null,
      retry: typeof data?.admissionRetry === 'string'
        ? selectionLabel(data.admissionRetry)
        : null,
      cleanup: typeof data?.cleanup === 'string'
        ? selectionLabel(data.cleanup)
        : null,
      scoped: number(filter?.scoped),
      loaded: number(filter?.loaded),
      eligible: number(filter?.eligible),
      candidates: number(data?.candidateCount),
      removed: counts(removed),
      blocked: counts(data?.blocked),
    }
  }
  catch {
    return null
  }
}

function diagnosticReason(row: OperationError) {
  switch (row.metadata.invalidRequestDiagnostic?.reason) {
    case 'tool_search_unsupported': return t('usage.lookup.reasons.tool_search_unsupported')
    case 'upstream_file_download_forbidden': return t('usage.lookup.reasons.upstream_file_download_forbidden')
    case 'plugin_audio_probe': return t('usage.lookup.reasons.plugin_audio_probe')
    case 'audio_too_short': return t('usage.lookup.reasons.audio_too_short')
    case 'reasoning_effort_unsupported': return t('usage.lookup.reasons.reasoning_effort_unsupported')
    case 'upstream_policy_violation': return t('usage.lookup.reasons.upstream_policy_violation')
    case 'prompt_cache_unsupported': return t('usage.lookup.reasons.prompt_cache_unsupported')
    case 'ws_connection_limit_reached': return t('usage.lookup.reasons.ws_connection_limit_reached')
  }
  if (row.metadata.continuationDiagnostic) {
    switch (row.metadata.continuationDiagnostic.reason) {
      case 'continuation_connection_expired': return t('usage.lookup.reasons.continuation_connection_expired')
      case 'continuation_connection_lost': return t('usage.lookup.reasons.continuation_connection_lost')
      case 'continuation_account_busy': return t('usage.lookup.reasons.continuation_account_busy')
      case 'continuation_quota_exhausted': return t('usage.lookup.reasons.continuation_quota_exhausted')
      case 'continuation_account_changed': return t('usage.lookup.reasons.continuation_account_changed')
      case 'continuation_credential_changed': return t('usage.lookup.reasons.continuation_credential_changed')
      case 'continuation_scope_unavailable': return t('usage.lookup.reasons.continuation_scope_unavailable')
      default: return row.metadata.continuationUnavailableReason
    }
  }
  if (row.failureClass === 'account_capacity_unavailable') {
    switch (row.metadata.accountCapacity?.reason) {
      case 'account_concurrency_full': return t('usage.lookup.reasons.account_concurrency_full')
      case 'account_lease_busy': return t('usage.lookup.reasons.account_lease_busy')
      case 'account_rate_limit_cooldown': return t('usage.lookup.reasons.account_rate_limit_cooldown')
      case 'account_queue_disabled': return t('usage.lookup.reasons.account_queue_disabled')
      default: return t('usage.lookup.reasons.account_capacity_unavailable')
    }
  }
  switch (row.metadata.upstreamFailure?.reason) {
    case 'upstream_overloaded': return t('usage.lookup.reasons.upstream_overloaded')
    case 'ws_service_restart': return t('usage.lookup.reasons.ws_service_restart')
    case 'ws_closed_before_terminal': return t('usage.lookup.reasons.ws_closed_before_terminal')
    case 'ws_tls_unexpected_eof': return t('usage.lookup.reasons.ws_tls_unexpected_eof')
    case 'ws_unexpected_eof': return t('usage.lookup.reasons.ws_unexpected_eof')
    case 'ws_connection_reset': return t('usage.lookup.reasons.ws_connection_reset')
    case 'ws_idle_timeout': return t('usage.lookup.reasons.ws_idle_timeout')
    case 'ws_handshake_unavailable': return t('usage.lookup.reasons.ws_handshake_unavailable')
    case 'sse_unexpected_eof': return t('usage.lookup.reasons.sse_unexpected_eof')
    case 'upstream_server_error': return t('usage.lookup.reasons.upstream_server_error')
    case 'upstream_search_failed': return t('usage.lookup.reasons.upstream_search_failed')
    case 'model_access_check_unavailable': return t('usage.lookup.reasons.model_access_check_unavailable')
  }
  if (!isHealth(row) && !isBillingSync(row) && (row.kind !== 'admin' || row.operation !== 'http_request'))
    return null
  switch (row.failureClass) {
    case 'redis_probe_failed': return t('usage.lookup.reasons.redis_probe_failed')
    case 'postgres_probe_failed': return t('usage.lookup.reasons.postgres_probe_failed')
    case 'file_logging_degraded': return t('usage.lookup.reasons.file_logging_degraded')
    case 'health_probe_timeout': return t('usage.lookup.reasons.health_probe_timeout')
    case 'health_probe_failed': return t('usage.lookup.reasons.health_probe_failed')
    case 'worker_lease_timeout': return t('usage.lookup.reasons.worker_lease_timeout')
    case 'redis_persistence_failed': return t('usage.lookup.reasons.redis_persistence_failed')
    case 'client_key_flush_failed': return t('usage.lookup.reasons.client_key_flush_failed')
    case 'budget_settlement_failed': return t('usage.lookup.reasons.budget_settlement_failed')
    case 'worker_stale': return t('usage.lookup.reasons.worker_stale')
    case 'worker_unhealthy': return t('usage.lookup.reasons.worker_unhealthy')
    case 'request_analytics_maintenance_failed': return t('usage.lookup.reasons.request_analytics_maintenance_failed')
    case 'health_check_failed': return t('usage.lookup.reasons.health_check_failed')
    case 'refresh_token_reused': return t('usage.lookup.reasons.refresh_token_reused')
    case 'session_expired': return t('usage.lookup.reasons.session_expired')
    case 'platform_rate_limited': return t('usage.lookup.reasons.platform_rate_limited')
    case 'platform_unauthorized': return t('usage.lookup.reasons.platform_unauthorized')
    case 'platform_forbidden': return t('usage.lookup.reasons.platform_forbidden')
    case 'platform_http_error': return t('usage.lookup.reasons.platform_http_error')
    case 'platform_response_invalid': return t('usage.lookup.reasons.platform_response_invalid')
    case 'platform_transport_failed': return t('usage.lookup.reasons.platform_transport_failed')
    case 'platform_store_failed': return t('usage.lookup.reasons.platform_store_failed')
    case 'platform_revision_conflict': return t('usage.lookup.reasons.platform_revision_conflict')
    case 'platform_sync_failed': return t('usage.lookup.reasons.platform_sync_failed')
    case 'dashboard_query_failed': return t('usage.lookup.reasons.dashboard_query_failed')
    case 'store_data_invalid': return t('usage.lookup.reasons.store_data_invalid')
    case 'provider_quota_invalid': return t('usage.lookup.reasons.provider_quota_invalid')
    case 'credential_data_invalid': return t('usage.lookup.reasons.credential_data_invalid')
    case 'provider_data_invalid': return t('usage.lookup.reasons.provider_data_invalid')
    case 'provider_unsupported': return t('usage.lookup.reasons.provider_unsupported')
    default: return isHealth(row)
      ? t('usage.lookup.reasons.health_check_failed')
      : null
  }
}

function budgetReason(reason: string | null) {
  switch (reason) {
    case 'budget_charge_recorded': return t('usage.lookup.selection.budget_charge_recorded')
    case 'budget_acceptance_unconfirmed': return t('usage.lookup.selection.budget_acceptance_unconfirmed')
    case 'budget_lock_timeout': return t('usage.lookup.reasons.budget_lock_timeout')
    case 'budget_pool_timeout': return t('usage.lookup.reasons.budget_pool_timeout')
    case 'budget_write_timeout': return t('usage.lookup.reasons.budget_write_timeout')
    default: return t('usage.lookup.reasons.budget_write_failed')
  }
}

function budgetStage(stage?: string | null) {
  switch (stage) {
    case 'begin': return t('usage.lookup.budgetStages.begin')
    case 'configure': return t('usage.lookup.budgetStages.configure')
    case 'lock_key': return t('usage.lookup.budgetStages.lock_key')
    case 'insert_charges': return t('usage.lookup.budgetStages.insert_charges')
    case 'advance_windows': return t('usage.lookup.budgetStages.advance_windows')
    case 'update_usage': return t('usage.lookup.budgetStages.update_usage')
    case 'commit': return t('usage.lookup.budgetStages.commit')
    default: return null
  }
}

function isBudget(row: OperationError) {
  return row.operation === 'settle_client_budget' && (
    (row.kind === 'store' && row.failureClass === 'budget_unavailable')
    || (row.kind === 'core' && row.failureClass === 'resource_unavailable')
  )
}

function diagnosticSummary(row: OperationError) {
  const admin = row.kind === 'admin' && row.operation === 'http_request'
  const ingress = row.kind === 'api' && row.operation === 'http_ingress'
  if (!admin && !ingress && !isBudget(row) && !isHealth(row) && !isBillingSync(row) && row.kind !== 'worker')
    return null
  try {
    const summary = JSON.parse(row.message)
    const budget = isBudget(row)
      ? {
          reason: row.kind === 'core'
            ? typeof summary?.headChargeUsd === 'string'
              ? 'budget_charge_recorded'
              : 'budget_acceptance_unconfirmed'
            : typeof summary?.reason === 'string'
              ? summary.reason
              : null,
          headCharge: typeof summary?.headChargeUsd === 'string'
            ? summary.headChargeUsd
            : null,
          logged: typeof summary?.headRequestLogged === 'boolean'
            ? summary.headRequestLogged
            : null,
          amount: typeof summary?.amountUsd === 'string'
            ? summary.amountUsd
            : null,
          batch: typeof summary?.batchSize === 'number'
            ? summary.batchSize
            : null,
          retries: typeof summary?.retryCount === 'number'
            ? summary.retryCount
            : null,
          failures: typeof summary?.failureCount === 'number'
            ? summary.failureCount
            : null,
          stage: typeof summary?.stage === 'string'
            ? summary.stage
            : null,
          first: localTime(summary?.firstFailedAt),
          last: localTime(summary?.lastFailedAt),
          duration: typeof summary?.durationMs === 'number'
            ? formatDuration(summary.durationMs)
            : null,
        }
      : null
    const quota = summary?.quota
    const health = isHealth(row)
      ? {
          first: localTime(summary?.firstFailedAt),
          last: localTime(summary?.lastFailedAt),
          recovered: localTime(row.metadata.recoveredAt),
          count: typeof summary?.consecutiveFailures === 'number'
            ? summary.consecutiveFailures
            : null,
          duration: typeof summary?.durationMs === 'number'
            ? formatDuration(summary.durationMs)
            : null,
          workerCode: typeof summary?.workerCode === 'string'
            ? summary.workerCode
            : null,
        }
      : null
    return {
      health,
      budget,
      stage: typeof quota?.stage === 'string'
        ? quota.stage
        : null,
      attempts: typeof quota?.attempts === 'number'
        ? quota.attempts
        : null,
      retry: localTime(quota?.nextRetryAt) ?? (quota?.stage
        ? t('usage.lookup.paused')
        : null),
      deferred: quota?.deferred === true,
      endpoint: (admin || ingress) && typeof summary?.method === 'string' && row.route && row.route !== '—'
        ? `${summary.method} ${row.route}`
        : null,
      id: !admin && !budget && typeof summary?.correlationId === 'string'
        ? summary.correlationId
        : null,
      message: typeof summary?.message === 'string'
        ? summary.message
        : null,
    }
  }
  catch {
    return row.kind !== 'worker'
      ? null
      : {
          health: null,
          budget: null,
          id: null,
          message: row.message,
          endpoint: null,
          stage: null,
          attempts: null,
          retry: null,
          deferred: false,
        }
  }
}

function diagnosticCauses(row: typeof rows.value[number]) {
  if (isBudget(row) || row.metadata.invalidRequestDiagnostic || row.metadata.continuationDiagnostic || row.metadata.upstreamFailure || row.failureClass === 'account_capacity_unavailable')
    return null
  const legacyInvalid = row.kind === 'admin' && row.operation === 'http_request' && row.failureClass === 'invalid'
  if (row.kind !== 'worker' && !isHealth(row) && !row.reason && !legacyInvalid)
    return null
  const details = row.errorDetails
  if (!details || !isFull.value)
    return null
  try {
    const messages: unknown = JSON.parse(details)?.causes?.messages
    if (Array.isArray(messages))
      return messages.filter((message, index) => typeof message === 'string' && message !== messages[index - 1]).join(' → ')
  }
  catch {
    // 旧版详情缺少结构时不直接展示原始数据
  }
  return null
}

const rows = computed(() => items.value.map((row) => {
  const summary = diagnosticSummary(row)
  const selection = selectionSummary(row)
  return {
    selection,
    ...row,
    informational: row.metadata.continuationDiagnostic?.informational || row.metadata.invalidRequestDiagnostic?.reason === 'plugin_audio_probe',
    summary,
    reason: selection
      ? selectionLabel(selection.code)
      : summary?.budget
        ? budgetReason(summary.budget.reason)
        : diagnosticReason(row),
  }
}))

function stageLabel(stage: string | null, operation: string) {
  switch (stage) {
    case 'access': return t('usage.lookup.access')
    case 'ingress': return t('usage.lookup.ingress')
    case 'admission': return t('usage.lookup.admission')
    default: return operation
  }
}

function source(row: OperationError) {
  if (isInternalCall(row))
    return 'internal'
  if (isBudget(row) || (row.kind === 'store' && row.operation === 'release_client_admission'))
    return 'system'
  const entry = (row.kind === 'admin' && row.operation === 'http_request')
    || (row.kind === 'api' && row.operation === 'http_ingress')
    || (row.kind === 'request_entry' && row.operation === 'reject')
  if (row.requestId || row.kind === 'model_request' || entry)
    return 'external'
  return 'system'
}

function identity(row: OperationError) {
  const system = source(row) === 'system'
  const key = row.clientApiKeyName || row.clientApiKeyId
  const fingerprint = row.metadata.keyFingerprint
  return [
    key,
    fingerprint && t('usage.lookup.fingerprintValue', { value: fingerprint }),
    system && !row.clientIp
      ? t('usage.lookup.system')
      : usageClientIp(row),
  ].filter(Boolean)
}

function detailFields(row: typeof rows.value[number]) {
  const selection = row.selection
  const health = row.summary?.health
  const budget = row.summary?.budget
  const meta = row.metadata
  const failure = meta.upstreamFailure
  const invalid = meta.invalidRequestDiagnostic
  const retry = invalid ?? failure
  const capacity = meta.accountCapacity
  const waitText = selection?.waitMs != null
    ? `${Math.max(1, Math.ceil(selection.waitMs / 1000))} s`
    : capacity?.retryAfterMs != null
      ? formatDuration(capacity.retryAfterMs)
      : null
  const continuation = meta.continuationDiagnostic
  const slots = capacity ?? continuation
  const yesNo = (value?: boolean | null) => value == null
    ? null
    : value
      ? t('usage.lookup.yes')
      : t('usage.lookup.no')
  const fields: [string, string | number | null][] = [
    [
      t('usage.lookup.source'),
      t(`usage.lookup.${source(row)}`),
    ],
    [
      t('usage.lookup.selection.leaseExpiredAt'),
      selection?.leaseExpiredAt ?? null,
    ],
    [
      t('usage.lookup.selection.recoveryLag'),
      selection?.recoveryLagMs == null
        ? null
        : formatDuration(selection.recoveryLagMs),
    ],
    [
      t('usage.lookup.selection.groups'),
      selection?.groups ?? null,
    ],
    [
      row.failureClass === 'key_concurrency_limited'
        ? t('usage.lookup.selection.activeUsage')
        : t('usage.lookup.selection.rpmUsage'),
      selection?.usage ?? null,
    ],
    [
      t('usage.lookup.selection.admission'),
      selection?.admission == null
        ? null
        : formatDuration(selection.admission),
    ],
    [
      t('usage.lookup.selection.retry'),
      selection?.retry ?? null,
    ],
    [
      t('usage.lookup.selection.cleanup'),
      selection?.cleanup ?? null,
    ],
    [
      t('usage.lookup.selection.scoped'),
      selection?.scoped ?? null,
    ],
    [
      t('usage.lookup.selection.loaded'),
      selection?.loaded ?? null,
    ],
    [
      t('usage.lookup.selection.eligible'),
      selection?.eligible ?? null,
    ],
    [
      t('usage.lookup.selection.removed'),
      selection?.removed ?? null,
    ],
    [
      t('usage.lookup.selection.candidates'),
      selection?.candidates ?? null,
    ],
    [
      t('usage.lookup.selection.blocked'),
      selection?.blocked ?? null,
    ],
    [
      t('usage.lookup.selection.detail'),
      selection?.message ?? null,
    ],
    [
      t('usage.lookup.budgetStage'),
      budgetStage(budget?.stage),
    ],
    [
      t('usage.lookup.budgetBatch'),
      budget?.batch ?? null,
    ],
    [
      t('usage.lookup.budgetAmount'),
      budget?.amount ?? null,
    ],
    [
      row.kind === 'core'
        ? t('usage.lookup.selection.requestCharge')
        : t('usage.lookup.budgetHeadCharge'),
      budget?.logged != null
        ? budget.headCharge ?? t('usage.lookup.budgetNoCharge')
        : null,
    ],
    [
      row.kind === 'core'
        ? t('usage.lookup.selection.requestLogged')
        : t('usage.lookup.budgetHeadLogged'),
      yesNo(budget?.logged),
    ],
    [
      t('usage.lookup.budgetRetries'),
      budget?.retries ?? null,
    ],
    [
      t('usage.lookup.firstFailed'),
      health?.first ?? budget?.first ?? null,
    ],
    [
      t('usage.lookup.lastFailed'),
      health?.last ?? budget?.last ?? null,
    ],
    [
      budget
        ? t('usage.lookup.budgetFailures')
        : t('usage.lookup.failures'),
      health?.count ?? budget?.failures ?? null,
    ],
    [
      t('usage.lookup.recoveryTime'),
      health?.recovered ?? localTime(meta.recoveredAt) ?? (budget && row.kind !== 'core'
        ? t('usage.lookup.unconfirmed')
        : health?.first || failure
          ? t('usage.lookup.noRecovery')
          : null),
    ],
    [
      t('usage.lookup.incidentDuration'),
      health?.duration ?? budget?.duration ?? null,
    ],
    [
      t('usage.lookup.workerCode'),
      health?.workerCode ?? null,
    ],
    [
      t('usage.lookup.healthReason'),
      health?.first && isFull.value
        ? row.summary?.message ?? null
        : null,
    ],
    [
      t('usage.lookup.billingStage'),
      row.summary?.stage ?? null,
    ],
    [
      t('usage.lookup.failures'),
      row.summary?.attempts ?? null,
    ],
    [
      t('usage.lookup.nextRetry'),
      row.summary?.retry ?? null,
    ],
    [
      health
        ? t('usage.lookup.component')
        : t('usage.lookup.worker'),
      row.summary?.id ?? null,
    ],
    [
      t('usage.error.errorMessage'),
      row.reason || row.summary?.message || null,
    ],
    [
      t('usage.error.errorDetails'),
      diagnosticCauses(row),
    ],
    [
      t('usage.error.failureClassification'),
      row.failureClass,
    ],
    [
      t('usage.error.errorCode'),
      row.providerErrorCode !== row.failureClass
        ? row.providerErrorCode
        : null,
    ],
    [
      t('usage.lookup.invalidStage'),
      invalidStage(invalid?.stage),
    ],
    [
      t('usage.lookup.invalidParam'),
      invalid?.parameter ?? null,
    ],
    [
      t('usage.lookup.pluginSource'),
      invalid?.pluginName ?? null,
    ],
    [
      t('usage.lookup.requestedEffort'),
      invalid?.parameter === 'reasoning.effort'
        ? row.reasoningEffort
        : null,
    ],
    [
      t('usage.lookup.supportedEfforts'),
      invalid?.supportedEfforts.join(', ') ?? null,
    ],
    [
      t('usage.lookup.reusedSocket'),
      yesNo(invalid?.reused),
    ],
    [
      t('usage.lookup.ageOnSend'),
      invalid?.connectionAgeMs != null
        ? formatDuration(invalid.connectionAgeMs)
        : null,
    ],
    [
      t('usage.lookup.idleOnSend'),
      invalid?.connectionIdleMs != null
        ? formatDuration(invalid.connectionIdleMs)
        : null,
    ],
    [
      t('usage.lookup.continuationReason'),
      continuation ? meta.continuationUnavailableReason : null,
    ],
    [
      t('usage.lookup.firstFailure'),
      continuation?.firstError ?? null,
    ],
    [
      t('usage.lookup.ownerAccount'),
      continuation?.owner
        ? isFull.value
          ? continuation.owner
          : maskAccountText(continuation.owner)
        : null,
    ],
    [
      t('usage.lookup.capacityDetail'),
      continuation
        ? capacity?.reason ?? null
        : null,
    ],
    [
      t('usage.lookup.replayWait'),
      continuation && meta.recoveryRetryDelayMs != null
        ? formatDuration(meta.recoveryRetryDelayMs)
        : null,
    ],
    [
      t('usage.lookup.replayDuration'),
      continuation && meta.recoveryTotalLatencyMs != null
        ? formatDuration(meta.recoveryTotalLatencyMs)
        : null,
    ],
    [
      t('usage.lookup.recoveryRequest'),
      continuation ? meta.recoveryRequestId : null,
    ],
    [
      t('usage.lookup.candidates'),
      capacity?.candidateCount ?? null,
    ],
    [
      t('usage.lookup.waitCandidates'),
      capacity?.waitCandidateCount ?? null,
    ],
    [
      t('usage.lookup.slotUsage'),
      slots?.usedSlots != null && slots.totalSlots != null
        ? `${slots.usedSlots} / ${slots.totalSlots}`
        : null,
    ],
    [
      t('usage.lookup.busyLeases'),
      capacity?.leaseBusyCount ?? null,
    ],
    [
      t('usage.lookup.frozenAccounts'),
      capacity?.frozenCount ?? null,
    ],
    [
      t('usage.lookup.rotation'),
      capacity
        ? capacity.pinned
          ? t('usage.lookup.pinned')
          : t('usage.lookup.noAlternative')
        : null,
    ],
    [
      t('usage.lookup.queueLimit'),
      capacity
        ? capacity.queueRejected
          ? t('usage.lookup.reselected')
          : capacity.queueLimit || t('usage.lookup.reasons.account_queue_disabled')
        : null,
    ],
    [
      t('usage.lookup.queueTimeout'),
      capacity?.queueLimit
        ? formatDuration(capacity.queueTimeoutMs)
        : null,
    ],
    [
      t('usage.lookup.retryDelay'),
      waitText,
    ],
    [
      t('usage.diagnostics.transport'),
      failure || continuation || invalid || ['process_interrupted', 'concurrency_queue_timeout'].includes(row.failureClass)
        ? row.transport
        : null,
    ],
    [
      t('usage.lookup.sentState'),
      failure || continuation || invalid || selection || row.failureClass === 'account_capacity_unavailable'
        ? row.upstreamSendState
        : null,
    ],
    [
      t('usage.lookup.exitReason'),
      failure || continuation || invalid
        ? meta.upstreamConnectionExitReason
        : null,
    ],
    [
      t('usage.lookup.closeCode'),
      failure?.closeCode ?? null,
    ],
    [
      t('usage.lookup.connectionAge'),
      (failure || continuation || invalid) && meta.upstreamConnectionAgeMs != null
        ? formatDuration(meta.upstreamConnectionAgeMs)
        : null,
    ],
    [
      t('usage.lookup.connectionIdle'),
      (failure || continuation || invalid) && meta.upstreamConnectionIdleMs != null
        ? formatDuration(meta.upstreamConnectionIdleMs)
        : null,
    ],
    [
      t('usage.lookup.firstText'),
      failure
        ? failure.firstTextMs == null
          ? t('usage.lookup.noText')
          : formatDuration(failure.firstTextMs)
        : null,
    ],
    [
      t('usage.lookup.committed'),
      yesNo(failure?.downstreamCommitted ?? selection?.committed),
    ],
    [
      t('usage.lookup.safe'),
      yesNo(retry?.retrySafe),
    ],
    [
      t('usage.lookup.retryStop'),
      retry
        ? retryStopReason(retry.retryStopReason)
        : null,
    ],
    [
      t('usage.fields.latency'),
      row.latencyMs == null
        ? null
        : `${row.latencyMs} ms`,
    ],
    [
      t('usage.fields.endpoint'),
      row.route === '—'
        ? null
        : row.summary?.endpoint || row.route,
    ],
    [
      t('usage.fields.model'),
      row.model,
    ],
    [
      t('usage.lookup.client'),
      row.clientStatusCode,
    ],
    [
      t('usage.error.upstreamStatusCode'),
      row.upstreamStatusCode,
    ],
    [
      t('usage.request.clientIp'),
      row.clientIp,
    ],
    [
      t('usage.lookup.key'),
      row.clientApiKeyName,
    ],
    [
      t('usage.error.clientKeyId'),
      row.clientApiKeyId,
    ],
    [
      t('usage.lookup.fingerprint'),
      row.metadata.keyFingerprint,
    ],
    [
      t('usage.lookup.account'),
      row.accountId && (isFull.value
        ? row.accountName || row.accountId
        : maskAccountText(row.accountName || row.accountId)),
    ],
    [
      t('usage.request.trySerialNumber'),
      row.attemptIndex,
    ],
    [
      row.requestId
        ? t('usage.error.requestId')
        : 'ID',
      row.requestId || row.id,
    ],
    [
      t('usage.error.upstreamRequestId'),
      row.upstreamRequestId,
    ],
    [
      'User-Agent',
      isFull.value ? row.userAgent : null,
    ],
  ]
  return fields.filter(([, value]) => value != null && value !== '')
}

function search() {
  query = {
    ...props.range(),
    search: props.keyword.trim() || undefined,
    origin: origin.value || undefined,
  }
  void reloadFromStart()
}

watch(origin, search)
onMounted(search)
defineExpose({ search, loading })

function resize(size: number) {
  pageSize.value = size
  void reloadFromStart()
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-3">
    <div class="flex flex-wrap items-center gap-3">
      <ZSelect v-model="origin" class="w-40" :options="origins" clearable :aria-label="t('usage.lookup.source')" :placeholder="t('usage.lookup.allSources')" />
      <p class="text-z-xs text-z-text-secondary">
        {{ t('usage.lookup.description') }}
      </p>
    </div>
    <div class="@container min-h-0 flex-1 overflow-auto text-z-sm" aria-live="polite">
      <p v-if="loading">
        {{ t('usage.lookup.loading') }}
      </p>
      <p v-else-if="error">
        {{ error }}
      </p>
      <p v-else-if="!items.length">
        {{ t('usage.lookup.empty') }}
      </p>
      <template v-else>
        <div class="log-grid sticky top-0 z-10 hidden rounded-z-sm bg-z-fill-secondary px-3 py-2 text-z-xs font-semibold text-z-text-secondary @min-[54rem]:grid">
          <span class="text-center">{{ t('usage.fields.time') }}</span>
          <span>{{ t('usage.filters.error') }}</span>
          <span>{{ t('usage.diagnostics.request') }}</span>
          <span>{{ t('usage.lookup.key') }} / IP</span>
          <span>{{ t('usage.request.statusCode') }}</span>
          <span class="text-right">{{ t('usage.fields.latency') }}</span>
        </div>
        <details v-for="row in rows" :key="row.id" class="group rounded-z-sm even:bg-z-fill-tertiary open:bg-z-fill-tertiary open:pb-3">
          <summary class="log-grid grid cursor-pointer list-none grid-cols-[minmax(0,1fr)_auto] items-center gap-y-2 rounded-z-sm px-3 py-3 hover:bg-z-fill-hover focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-z-control-outline">
            <span class="hidden @min-[54rem]:block">
              <UsageTimeCell :value="row.createdAtDisplay" />
            </span>
            <span class="grid min-w-0 gap-1">
              <code class="wrap-anywhere text-z-xs font-semibold" :class="row.informational ? 'text-z-text-secondary' : row.metadata.recoveredAt ? 'text-z-success-text' : 'text-z-error-text'">{{ row.selection?.code || row.summary?.budget?.reason || row.metadata.invalidRequestDiagnostic?.reason || row.metadata.continuationDiagnostic?.reason || row.metadata.accountCapacity?.reason || row.metadata.upstreamFailure?.reason || row.providerErrorCode || row.failureClass }}</code>
              <span class="flex flex-wrap items-center gap-x-2 text-z-xs text-z-text-secondary">
                <span class="wrap-anywhere">{{ row.summary?.deferred ? t('usage.lookup.deferred') : row.reason || row.summary?.message || stageLabel(row.metadata.stage, row.operation) }}</span>
                <span v-if="row.metadata.recoveryAttemptCount">{{ t('usage.diagnostics.retries', { count: row.metadata.recoveryAttemptCount }) }}</span>
                <span v-if="row.informational">{{ t('usage.lookup.notice') }}</span>
                <span v-if="row.metadata.continuationDiagnostic?.recoveryStatus === 'unconfirmed'">{{ t('usage.lookup.unconfirmed') }}</span>
                <span v-else-if="row.metadata.continuationDiagnostic?.recoveryStatus === 'delayed'" class="text-z-success-text">{{ t('usage.lookup.delayedRecovery') }}</span>
                <span v-else-if="row.metadata.recoveredAt" class="text-z-success-text">{{ t('usage.lookup.recovered') }}</span>
              </span>
            </span>
            <span class="hidden min-w-0 gap-1 @min-[54rem]:grid">
              <span class="truncate font-medium">{{ isBillingSync(row) ? t('usage.lookup.billingSync') : row.summary?.budget ? t('usage.lookup.budgetSettlement') : row.summary?.id || row.summary?.endpoint || row.model || row.route || '—' }}</span>
              <span v-if="row.model && row.route && row.route !== '—'" class="truncate text-z-xs text-z-text-secondary">{{ row.route }}</span>
            </span>
            <span class="hidden min-w-0 gap-1 @min-[54rem]:grid">
              <span v-for="(value, index) in identity(row)" :key="index" class="wrap-anywhere" :class="index > 0 && 'font-mono text-z-xs text-z-text-secondary'">{{ value }}</span>
            </span>
            <span class="hidden gap-1 text-z-xs tabular-nums @min-[54rem]:grid">
              <span v-if="row.clientStatusCode">{{ t('usage.lookup.client') }} {{ row.clientStatusCode }}</span>
              <span v-if="row.upstreamStatusCode" class="text-z-text-secondary">{{ t('usage.lookup.upstream') }} {{ row.upstreamStatusCode }}</span>
              <span v-if="!row.clientStatusCode && !row.upstreamStatusCode" class="text-z-text-secondary">—</span>
            </span>
            <span class="hidden text-right tabular-nums @min-[54rem]:block">{{ formatDuration(row.latencyMs) }}</span>
            <ChevronDown class="size-4 text-z-text-secondary transition-transform group-open:rotate-180" aria-hidden="true" />
            <span class="col-span-full flex flex-wrap gap-x-3 text-z-xs text-z-text-secondary wrap-anywhere @min-[54rem]:hidden">
              <time>{{ row.createdAtDisplay }}</time>
              <span v-for="(value, index) in identity(row)" :key="index">{{ value }}</span>
              <span v-if="row.summary?.health">{{ row.summary.id }}</span>
              <span v-if="row.model">{{ row.model }}</span>
              <span v-if="row.latencyMs != null">{{ formatDuration(row.latencyMs) }}</span>
            </span>
          </summary>
          <dl class="mx-3 grid gap-x-6 gap-y-2 rounded-z-sm bg-z-bg-container p-3 text-z-xs wrap-anywhere @min-[40rem]:grid-cols-2">
            <div v-for="[label, value] in detailFields(row)" :key="label" class="grid grid-cols-[7rem_minmax(0,1fr)] gap-2">
              <dt class="text-z-text-secondary">
                {{ label }}
              </dt>
              <dd class="font-mono select-text">
                {{ value }}
              </dd>
            </div>
          </dl>
        </details>
      </template>
    </div>
    <ZPagination :current-page="currentPage" :page-size="pageSize" :total="total" :disabled="loading" @update:current-page="execute($event)" @size-change="resize" />
  </div>
</template>

<style scoped>
.log-grid {
  column-gap: 1rem;
  @container (min-width: 54rem) {
    grid-template-columns: 6rem minmax(0, 1.6fr) minmax(0, 1.2fr) minmax(0, 1fr) 7rem 5rem 1rem;
  }
}
</style>
